//! Native RFC 3501 async IMAP client with exact `{N}` literal reading, `UIDVALIDITY` +
//! `UID SEARCH`/`UID FETCH` incremental sync, historical `SINCE` backfill, `mail-parser` MIME +
//! attachment decoding, and live non-destructive connection diagnostics.

use chrono::{Duration, Utc};
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use statera_pqc::build_tls13_pqc_client_config;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::transports::mail_mime::{InboundImapMessage, parse_raw_rfc5322};
use crate::transports::mail_oauth::{MailCredential, encode_xoauth2_sasl};

const IMAP_SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const MAX_IMAP_LINE: u64 = 64 * 1024;
const MAX_LITERAL_BYTES: usize = 10 * 1024 * 1024;
const MAX_CMD_LITERAL_BYTES: usize = 12 * 1024 * 1024;
const MAX_BATCH_BYTES: usize = 32 * 1024 * 1024;
const MAX_REPLY_LINES: usize = 8192;

#[derive(Debug, Clone)]
pub struct ImapSyncOptions {
    pub folder: String,
    pub since_uid: Option<u64>,
    pub older_before_uid: Option<u64>,
    pub prev_uid_validity: u64,
    pub backfill_days: Option<u32>,
    pub unseen_only: bool,
    pub limit: usize,
    pub allow_local_plain: bool,
}

impl Default for ImapSyncOptions {
    fn default() -> Self {
        Self {
            folder: "INBOX".to_owned(),
            since_uid: None,
            older_before_uid: None,
            prev_uid_validity: 0,
            backfill_days: Some(30),
            unseen_only: false,
            limit: 50,
            allow_local_plain: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImapSyncBatch {
    pub folder: String,
    pub uid_validity: u64,
    pub highest_uid: u64,
    pub messages: Vec<InboundImapMessage>,
    pub skipped_oversized_uids: Vec<u64>,
    pub unparseable_uids: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImapTestReport {
    pub ok: bool,
    pub greeting: String,
    pub uid_validity: u64,
    pub exists_count: u64,
    pub detail: String,
}

fn plaintext_peer_allowed(tcp: &TcpStream) -> bool {
    tcp.peer_addr().is_ok_and(|a| a.ip().is_loopback())
}

fn sanitize_imap_quoted(raw: &str, label: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err(format!("invalid IMAP {label} (control characters rejected)"));
    }
    Ok(raw.replace('\\', "\\\\").replace('"', "\\\""))
}

async fn read_line_bounded<R: AsyncRead + Unpin>(
    io: &mut BufReader<R>,
    label: &str,
) -> Result<Option<String>, String> {
    let mut line = String::new();
    let n = io
        .take(MAX_IMAP_LINE + 1)
        .read_line(&mut line)
        .await
        .map_err(|e| format!("{label} read failed: {e}"))?;
    if n == 0 {
        return Ok(None);
    }
    if u64::try_from(n).unwrap_or(u64::MAX) > MAX_IMAP_LINE {
        return Err(format!("{label} line exceeded 64 KiB cap"));
    }
    Ok(Some(line))
}

fn trailing_literal_len(trimmed_line: &str) -> Option<usize> {
    let rest = trimmed_line.strip_suffix('}')?;
    let brace = rest.rfind('{')?;
    let digits = &rest[brace + 1..];
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<usize>().ok()
}

struct ImapResponse {
    lines: Vec<String>,
    literals: Vec<Vec<u8>>,
}

async fn imap_cmd<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    tag: &str,
    cmd: &str,
    label: &str,
) -> Result<ImapResponse, String> {
    io.get_mut()
        .write_all(format!("{tag} {cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("IMAP {label} write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("IMAP {label} flush failed: {e}"))?;
    let mut lines = Vec::new();
    let mut literals = Vec::new();
    let mut cmd_lit_bytes = 0_usize;
    let ok_prefix = format!("{tag} OK");
    let bad_prefix = format!("{tag} BAD");
    let no_prefix = format!("{tag} NO");
    for _ in 0..MAX_REPLY_LINES {
        let Some(raw_line) = read_line_bounded(io, &format!("IMAP {label}")).await? else {
            break;
        };
        let trimmed = raw_line.trim_end_matches(['\r', '\n']).to_owned();
        if trimmed.starts_with(&ok_prefix) {
            return Ok(ImapResponse { lines, literals });
        }
        if label == "LOGIN" && trimmed.starts_with("+ ") {
            let _ = io.get_mut().write_all(b"\r\n").await;
            let _ = io.get_mut().flush().await;
            continue;
        }
        if trimmed.starts_with(&bad_prefix) || trimmed.starts_with(&no_prefix) {
            if label == "LOGIN" {
                return Err("IMAP authentication rejected (check credentials or re-authorize OAuth2)".to_owned());
            }
            return Err(format!("IMAP {label} rejected: {}", trimmed.chars().take(180).collect::<String>()));
        }
        if let Some(lit_len) = trailing_literal_len(&trimmed) {
            if lit_len > MAX_LITERAL_BYTES || cmd_lit_bytes.saturating_add(lit_len) > MAX_CMD_LITERAL_BYTES {
                return Err(format!("IMAP {label} message exceeded safety cap"));
            }
            let mut buf = Vec::with_capacity(lit_len.min(64 * 1024));
            let mut remaining = lit_len;
            let mut chunk = [0_u8; 8192];
            while remaining > 0 {
                let want = remaining.min(chunk.len());
                let n = io.read(&mut chunk[..want]).await
                    .map_err(|e| format!("IMAP {label} literal read failed: {e}"))?;
                if n == 0 {
                    return Err(format!("IMAP {label} connection closed mid-literal"));
                }
                buf.extend_from_slice(&chunk[..n]);
                remaining -= n;
            }
            cmd_lit_bytes = cmd_lit_bytes.saturating_add(buf.len());
            literals.push(buf);
        }
        lines.push(trimmed);
    }
    Err(format!("IMAP {label} reply ended before completion"))
}

fn parse_uid_validity(lines: &[String]) -> u64 {
    for line in lines {
        let up = line.to_ascii_uppercase();
        if let Some(pos) = up.find("UIDVALIDITY") {
            let after = &up[pos + "UIDVALIDITY".len()..];
            if let Some(tok) = after
                .split(|c: char| !c.is_ascii_digit())
                .find(|s| !s.is_empty())
                && let Ok(v) = tok.parse::<u64>()
            {
                return v;
            }
        }
    }
    0
}

fn parse_exists_count(lines: &[String]) -> u64 {
    for line in lines {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3
            && parts[0] == "*"
            && parts[2].eq_ignore_ascii_case("EXISTS")
            && let Ok(n) = parts[1].parse::<u64>()
        {
            return n;
        }
    }
    0
}

fn parse_search_ids(lines: &[String]) -> Vec<u64> {
    let mut ids = Vec::new();
    for line in lines {
        if let Some(rest) = line.strip_prefix("* SEARCH") {
            for tok in rest.split_whitespace() {
                if let Ok(n) = tok.parse::<u64>() {
                    ids.push(n);
                }
            }
        }
    }
    ids
}

fn format_imap_since(days: u32) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let cutoff = Utc::now() - Duration::days(i64::from(days.clamp(1, 3650)));
    let month_idx = usize::try_from(cutoff.format("%m").to_string().parse::<u32>().unwrap_or(1))
        .unwrap_or(1)
        .saturating_sub(1)
        .min(11);
    format!(
        "{:02}-{}-{}",
        cutoff.format("%d"),
        MONTHS[month_idx],
        cutoff.format("%Y")
    )
}

async fn imap_authenticate<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>, tag: &str, username: &str, cred: &MailCredential,
) -> Result<(), String> {
    match cred {
        MailCredential::Password(pass) => {
            let u = sanitize_imap_quoted(username, "username")?;
            let p = sanitize_imap_quoted(pass, "password")?;
            let _ = imap_cmd(io, tag, &format!("LOGIN \"{u}\" \"{p}\""), "LOGIN").await?;
            Ok(())
        }
        MailCredential::XOAuth2(token) => {
            let sasl = encode_xoauth2_sasl(username, token)?;
            let _ = imap_cmd(io, tag, &format!("AUTHENTICATE XOAUTH2 {sasl}"), "LOGIN").await?;
            Ok(())
        }
    }
}

async fn run_imap_batch<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    username: &str,
    cred: &MailCredential,
    opts: &ImapSyncOptions,
) -> Result<ImapSyncBatch, String> {
    let greet = read_line_bounded(&mut io, "IMAP greeting")
        .await?
        .unwrap_or_default();
    if !greet.contains("OK") {
        return Err("unexpected IMAP server greeting".to_owned());
    }
    let esc_folder = sanitize_imap_quoted(
        if opts.folder.trim().is_empty() { "INBOX" } else { opts.folder.trim() },
        "folder",
    )?;
    imap_authenticate(&mut io, "A1", username, cred).await?;
    let sel = imap_cmd(&mut io, "A2", &format!("EXAMINE \"{esc_folder}\""), "EXAMINE").await;
    let sel = match sel {
        Ok(r) => r,
        Err(_) => imap_cmd(&mut io, "A2B", &format!("SELECT \"{esc_folder}\""), "SELECT").await?,
    };
    let uid_validity = parse_uid_validity(&sel.lines);
    let effective_since_uid = if opts.prev_uid_validity != 0
        && uid_validity != 0
        && uid_validity != opts.prev_uid_validity
    {
        None
    } else {
        opts.since_uid.filter(|&u| u > 0)
    };

    let search_criteria = if opts.unseen_only {
        "UNSEEN".to_owned()
    } else if let Some(before_uid) = opts.older_before_uid.filter(|&u| u > 1) {
        format!("UID 1:{}", before_uid - 1)
    } else if let Some(last_uid) = effective_since_uid {
        format!("UID {}:*", last_uid.saturating_add(1))
    } else if let Some(days) = opts.backfill_days {
        format!("SINCE {}", format_imap_since(days))
    } else {
        "ALL".to_owned()
    };

    let mut use_uid_mode = true;
    let uid_search = imap_cmd(&mut io, "A3", &format!("UID SEARCH {search_criteria}"), "UID SEARCH").await;
    let mut ids = if let Ok(resp) = uid_search
        && resp.lines.iter().any(|l| l.starts_with("* SEARCH"))
    {
        parse_search_ids(&resp.lines)
    } else {
        // Fallback ONLY when server rejects UID SEARCH or omits the RFC 3501 `* SEARCH` reply
        // (never when a compliant server returns `* SEARCH` empty + OK!).
        let fallback_crit = if opts.unseen_only { "UNSEEN" } else { "ALL" };
        let resp = imap_cmd(&mut io, "A3B", &format!("SEARCH {fallback_crit}"), "SEARCH")
            .await
            .map_err(|e| format!("IMAP UID SEARCH and fallback SEARCH failed in '{esc_folder}': {e}"))?;
        use_uid_mode = false;
        parse_search_ids(&resp.lines)
    };

    if let Some(before_uid) = opts.older_before_uid.filter(|&u| u > 1)
        && use_uid_mode
    {
        ids.retain(|&u| u < before_uid);
    } else if let Some(last_uid) = effective_since_uid
        && use_uid_mode
    {
        ids.retain(|&u| u > last_uid);
    }
    ids.sort_unstable();
    let max_n = opts.limit.clamp(1, 500);
    if ids.len() > max_n {
        if effective_since_uid.is_some() && opts.older_before_uid.is_none() {
            // Contiguous forward cursor: process oldest unread batch first so last_uid never skips messages.
            ids.truncate(max_n);
        } else {
            let start = ids.len() - max_n;
            ids = ids[start..].to_vec();
        }
    }

    let mut highest_uid = effective_since_uid.unwrap_or(0);
    let mut batch_bytes = 0_usize;
    let mut messages = Vec::new();
    let mut skipped_oversized_uids = Vec::new();
    let mut unparseable_uids = Vec::new();
    for (idx, id) in ids.into_iter().enumerate() {
        if batch_bytes >= MAX_BATCH_BYTES { break; }
        let tag = format!("F{}", idx + 1);
        let cmd = if use_uid_mode { format!("UID FETCH {id} (BODY.PEEK[])") } else { format!("FETCH {id} (BODY.PEEK[])") };
        let fetched = match imap_cmd(&mut io, &tag, &cmd, "FETCH").await {
            Ok(f) => f,
            Err(e) if e.contains("safety cap") => {
                if use_uid_mode && id > highest_uid { highest_uid = id; }
                skipped_oversized_uids.push(id);
                eprintln!("[imap_client] folder '{esc_folder}' UID {id} skipped (exceeds 10 MiB safety cap): {e}");
                break;
            }
            Err(e) => return Err(e),
        };
        let raw_bytes: Vec<u8> = if let Some(lit) = fetched.literals.into_iter().max_by_key(Vec::len) { lit } else {
            fetched.lines.into_iter().filter(|l| !l.starts_with("* ") && l != ")").collect::<Vec<_>>().join("\r\n").into_bytes()
        };
        batch_bytes = batch_bytes.saturating_add(raw_bytes.len());
        if use_uid_mode && id > highest_uid { highest_uid = id; }
        let msg_uid = if use_uid_mode { id.to_string() } else { format!("seq:{id}") };
        if let Some(msg) = parse_raw_rfc5322(msg_uid, &raw_bytes) {
            messages.push(msg);
        } else {
            unparseable_uids.push(id);
            eprintln!("[imap_client] folder '{esc_folder}' UID {id} failed RFC 5322 parsing ({} bytes)", raw_bytes.len());
        }
    }
    let _ = imap_cmd(&mut io, "A9", "LOGOUT", "LOGOUT").await;
    Ok(ImapSyncBatch { folder: esc_folder, uid_validity, highest_uid, messages, skipped_oversized_uids, unparseable_uids })
}

async fn run_imap_probe<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    username: &str,
    cred: &MailCredential,
    folder: &str,
) -> Result<ImapTestReport, String> {
    let greet = read_line_bounded(&mut io, "IMAP greeting")
        .await?
        .unwrap_or_default();
    if !greet.contains("OK") {
        return Err("unexpected IMAP server greeting".to_owned());
    }
    let esc_folder = sanitize_imap_quoted(
        if folder.trim().is_empty() { "INBOX" } else { folder.trim() },
        "folder",
    )?;
    imap_authenticate(&mut io, "T1", username, cred).await?;
    let sel = imap_cmd(&mut io, "T2", &format!("EXAMINE \"{esc_folder}\""), "EXAMINE").await;
    let sel = match sel {
        Ok(r) => r,
        Err(_) => imap_cmd(&mut io, "T2B", &format!("SELECT \"{esc_folder}\""), "SELECT").await?,
    };
    let uid_validity = parse_uid_validity(&sel.lines);
    let exists_count = parse_exists_count(&sel.lines);
    let _ = imap_cmd(&mut io, "T9", "LOGOUT", "LOGOUT").await;
    Ok(ImapTestReport {
        ok: true,
        greeting: greet.trim().chars().take(120).collect(),
        uid_validity,
        exists_count,
        detail: format!("Connected cleanly to {esc_folder} ({exists_count} messages available)"),
    })
}

/// Fetch inbound emails via native async IMAP (`IMAPS` TLS 1.3 or local loopback plaintext).
pub async fn imap_sync_folder(
    host: &str, port: u16, use_tls: bool, username: &str, password: &str, opts: &ImapSyncOptions,
) -> Result<ImapSyncBatch, String> {
    imap_sync_folder_auth(host, port, use_tls, username, &MailCredential::Password(password.to_owned()), opts).await
}

pub async fn imap_sync_folder_auth(
    host: &str, port: u16, use_tls: bool, username: &str, cred: &MailCredential, opts: &ImapSyncOptions,
) -> Result<ImapSyncBatch, String> {
    let (host_owned, user_owned, cred_owned, opts_owned, allow_local) = (host.to_owned(), username.to_owned(), cred.clone(), opts.clone(), opts.allow_local_plain);
    tokio::time::timeout(IMAP_SYNC_TIMEOUT, async move {
        if !use_tls && !allow_local { return Err("Plaintext IMAP is disabled in production (enable IMAPS TLS on port 993)".to_owned()); }
        let policy = if !allow_local {
            if crate::egress::is_egress_allowlisted(&host_owned, port) { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::PublicHttps }
        } else if use_tls { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::LoopbackOnly };
        let tcp = crate::egress::dial_pinned_tcp(&host_owned, port, policy).await.map_err(|e| format!("IMAP connect failed: {e}"))?;
        if use_tls {
            let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
            let server_name = ServerName::try_from(host_owned.trim_matches(['[', ']']).to_owned()).map_err(|e| format!("invalid IMAP TLS host {host_owned}: {e}"))?;
            let tls_stream = TlsConnector::from(tls_cfg).connect(server_name, tcp).await.map_err(|e| format!("IMAPS handshake failed: {e}"))?;
            run_imap_batch(BufReader::new(tls_stream), &user_owned, &cred_owned, &opts_owned).await
        } else {
            if !plaintext_peer_allowed(&tcp) { return Err("refusing plaintext IMAP LOGIN to public host (enable TLS)".to_owned()); }
            run_imap_batch(BufReader::new(tcp), &user_owned, &cred_owned, &opts_owned).await
        }
    }).await.map_err(|_| "IMAP sync timed out after 60s".to_owned())?
}

/// Non-destructive live IMAP login + folder check for the Mailbox Setup UI.
pub async fn imap_test_connection(
    host: &str, port: u16, use_tls: bool, username: &str, password: &str, folder: &str, allow_local: bool,
) -> Result<ImapTestReport, String> {
    imap_test_connection_auth(host, port, use_tls, username, &MailCredential::Password(password.to_owned()), folder, allow_local).await
}

pub async fn imap_test_connection_auth(
    host: &str, port: u16, use_tls: bool, username: &str, cred: &MailCredential, folder: &str, allow_local: bool,
) -> Result<ImapTestReport, String> {
    let (host_owned, user_owned, cred_owned, folder_owned) = (host.to_owned(), username.to_owned(), cred.clone(), folder.to_owned());
    tokio::time::timeout(std::time::Duration::from_secs(20), async move {
        if !use_tls && !allow_local { return Err("Plaintext IMAP is disabled in production (enable IMAPS TLS on port 993)".to_owned()); }
        let policy = if !allow_local {
            if crate::egress::is_egress_allowlisted(&host_owned, port) { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::PublicHttps }
        } else if use_tls { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::LoopbackOnly };
        let tcp = crate::egress::dial_pinned_tcp(&host_owned, port, policy).await.map_err(|e| format!("IMAP connect failed: {e}"))?;
        if use_tls {
            let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
            let server_name = ServerName::try_from(host_owned.trim_matches(['[', ']']).to_owned()).map_err(|e| format!("invalid IMAP TLS host {host_owned}: {e}"))?;
            let tls_stream = TlsConnector::from(tls_cfg).connect(server_name, tcp).await.map_err(|e| format!("IMAPS handshake failed: {e}"))?;
            run_imap_probe(BufReader::new(tls_stream), &user_owned, &cred_owned, &folder_owned).await
        } else {
            if !plaintext_peer_allowed(&tcp) { return Err("refusing plaintext IMAP LOGIN to public host (enable TLS)".to_owned()); }
            run_imap_probe(BufReader::new(tcp), &user_owned, &cred_owned, &folder_owned).await
        }
    }).await.map_err(|_| "IMAP connection test timed out after 20s".to_owned())?
}
