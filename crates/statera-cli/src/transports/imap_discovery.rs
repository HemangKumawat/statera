//! RFC 3501 IMAP folder discovery (`Sent`/`Gesendete Objekte` & `Spam`/`Junk`/`Spamverdacht`)
//! and lightweight `Sent` header recipient harvesting to bootstrap Calm Mail history (`Phase 29`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use rustls::pki_types::ServerName;
use statera_pqc::build_tls13_pqc_client_config;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_rustls::TlsConnector;

const DISCOVERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);
const MAX_LINE: u64 = 64 * 1024;
const MAX_HDR_LITERAL: usize = 256 * 1024;
const MAX_SENT_HEADERS: usize = 120;

#[derive(Debug, Clone, Default)]
pub struct ImapDiscoveryResult {
    pub sent_folder: Option<String>,
    pub spam_folder: Option<String>,
    pub sent_recipients: Vec<String>,
    pub warning: Option<String>,
}

fn sanitize_quoted(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("control chars rejected in IMAP string".to_owned());
    }
    Ok(raw.replace('\\', "\\\\").replace('"', "\\\""))
}

fn trailing_literal(trimmed: &str) -> Option<usize> {
    let rest = trimmed.strip_suffix('}')?;
    let brace = rest.rfind('{')?;
    let digits = &rest[brace + 1..];
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<usize>().ok()
}

async fn read_line<R: AsyncRead + Unpin>(io: &mut BufReader<R>) -> Result<Option<String>, String> {
    let mut line = String::new();
    let n = io
        .take(MAX_LINE + 1)
        .read_line(&mut line)
        .await
        .map_err(|e| format!("IMAP discovery read failed: {e}"))?;
    if n == 0 {
        return Ok(None);
    }
    if u64::try_from(n).unwrap_or(u64::MAX) > MAX_LINE {
        return Err("IMAP discovery response line exceeded 64 KiB cap".to_owned());
    }
    Ok(Some(line))
}

async fn cmd<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    tag: &str,
    command: &str,
) -> Result<(Vec<String>, Vec<Vec<u8>>), String> {
    io.get_mut()
        .write_all(format!("{tag} {command}\r\n").as_bytes())
        .await
        .map_err(|e| format!("IMAP write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("IMAP flush failed: {e}"))?;
    let mut lines = Vec::new();
    let mut literals = Vec::new();
    let ok_p = format!("{tag} OK");
    let no_p = format!("{tag} NO");
    let bad_p = format!("{tag} BAD");
    let mut total_literal_bytes: usize = 0;
    let max_total_literal_bytes: usize = 4 * 1024 * 1024;
    for _ in 0..4096 {
        let Some(raw) = read_line(io).await? else {
            break;
        };
        let trimmed = raw.trim_end_matches(['\r', '\n']).to_owned();
        if trimmed.starts_with(&ok_p) {
            return Ok((lines, literals));
        }
        if trimmed.starts_with(&no_p) || trimmed.starts_with(&bad_p) {
            return Err(trimmed);
        }
        if let Some(len) = trailing_literal(&trimmed) {
            if len > MAX_HDR_LITERAL || total_literal_bytes.saturating_add(len) > max_total_literal_bytes {
                return Err("IMAP header literal exceeded cap".to_owned());
            }
            total_literal_bytes += len;
            let mut buf = vec![0_u8; len];
            io.read_exact(&mut buf)
                .await
                .map_err(|e| format!("IMAP literal read failed: {e}"))?;
            // Recombine `{N}` literal folder names on `* LIST` lines cleanly so non-ASCII folders parse.
            if trimmed.starts_with("* LIST ") && len <= 256 {
                let prefix = trimmed.rsplit_once('{').map_or(trimmed.as_str(), |(p, _)| p);
                let lit_str = String::from_utf8_lossy(&buf);
                let escaped = lit_str.replace('\\', "\\\\").replace('"', "\\\"");
                lines.push(format!("{prefix}\"{escaped}\""));
                continue;
            }
            literals.push(buf);
        }
        lines.push(trimmed);
    }
    Err("IMAP reply ended early".to_owned())
}

/// Decode RFC 3501 Modified UTF-7 folder names (e.g., `Entw&APw-rfe` -> `Entwürfe`).
pub fn decode_imap_mutf7(raw: &str) -> String {
    use base64::Engine as _;
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(dash) = after.find('-') else {
            out.push('&');
            out.push_str(after);
            return out;
        };
        if dash == 0 {
            out.push('&');
        } else {
            let b64 = after[..dash].replace(',', "/");
            let pad = (4 - (b64.len() % 4)) % 4;
            let padded = format!("{b64}{}", "=".repeat(pad));
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(padded.as_bytes()) {
                let u16s: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| u16::from_be_bytes(c))
                    .collect();
                out.push_str(&String::from_utf16_lossy(&u16s));
            } else {
                out.push('&');
                out.push_str(&after[..dash]);
                out.push('-');
            }
        }
        rest = &after[dash + 1..];
    }
    out.push_str(rest);
    out
}

/// Parse IMAP `* LIST (\Flags) "/" "Folder Name"` line into `(flags_lower, raw_folder, decoded_lower)`.
pub fn parse_list_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("* LIST ")?;
    let open = rest.find('(')?;
    let close = rest[open..].find(')')? + open;
    let flags = rest[open + 1..close].to_ascii_lowercase();
    let after_flags = rest[close + 1..].trim_start();
    // Skip hierarchy delimiter (`"/"`, `"."`, or `NIL`)
    let after_delim = if let Some(s) = after_flags.strip_prefix('"') {
        let end = s.find('"')?;
        s[end + 1..].trim_start()
    } else {
        let sp = after_flags.find(' ')?;
        after_flags[sp + 1..].trim_start()
    };
    let folder = if let Some(s) = after_delim.strip_prefix('"') {
        s.strip_suffix('"')
            .unwrap_or(s)
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        after_delim.to_owned()
    };
    if folder.is_empty() {
        return None;
    }
    Some((flags, folder))
}

fn classify_special_folders(lines: &[String]) -> (Option<String>, Option<String>) {
    let mut sent = None;
    let mut spam = None;
    for line in lines {
        let Some((flags, folder)) = parse_list_line(line) else {
            continue;
        };
        if flags.contains("\\noselect") {
            continue;
        }
        let decoded_low = decode_imap_mutf7(&folder).to_lowercase();
        let leaf = decoded_low.rsplit(['/', '.']).next().unwrap_or(&decoded_low);
        if sent.is_none()
            && (flags.contains("\\sent")
                || matches!(
                    leaf,
                    "sent"
                        | "sent items"
                        | "sent messages"
                        | "sent mail"
                        | "gesendet"
                        | "gesendete"
                        | "gesendete objekte"
                        | "gesendete elemente"
                ))
        {
            sent = Some(folder.clone());
        }
        if spam.is_none()
            && (flags.contains("\\junk")
                || matches!(
                    leaf,
                    "spam" | "junk" | "junk e-mail" | "junk-e-mail" | "spamverdacht" | "bulk"
                ))
        {
            spam = Some(folder);
        }
    }
    (sent, spam)
}

/// Extract normalized email addresses from raw `To:` / `Cc:` header text.
pub fn extract_emails_from_headers(raw: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for tok in raw.split(|c: char| {
        c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"' | '\'' | '(' | ')')
    }) {
        let t = tok.trim().to_ascii_lowercase();
        if let Some((local, dom)) = t.split_once('@')
            && !local.is_empty()
            && dom.contains('.')
            && !dom.starts_with('.')
            && !dom.ends_with('.')
            && t.len() <= 160
        {
            set.insert(t);
        }
    }
    set.into_iter().collect()
}

use crate::transports::mail_oauth::{MailCredential, encode_xoauth2_sasl};

async fn run_discovery<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    username: &str,
    cred: &MailCredential,
) -> Result<ImapDiscoveryResult, String> {
    let greet = read_line(&mut io).await?.unwrap_or_default();
    if !greet.contains("OK") {
        return Err("unexpected IMAP greeting".to_owned());
    }
    match cred {
        MailCredential::Password(pass) => {
            let u = sanitize_quoted(username)?;
            let p = sanitize_quoted(pass)?;
            let _ = cmd(&mut io, "D1", &format!("LOGIN \"{u}\" \"{p}\"")).await?;
        }
        MailCredential::XOAuth2(tok) => {
            let sasl = encode_xoauth2_sasl(username, tok)?;
            let _ = cmd(&mut io, "D1", &format!("AUTHENTICATE XOAUTH2 {sasl}")).await?;
        }
    }
    let mut warnings: Vec<String> = Vec::new();
    let list_lines = match cmd(&mut io, "D2", "LIST \"\" \"*\"").await {
        Ok((lines, _)) => lines,
        Err(e) => {
            warnings.push(format!("IMAP LIST failed: {e}"));
            Vec::new()
        }
    };
    let (sent_folder, spam_folder) = classify_special_folders(&list_lines);
    let mut recipients = BTreeSet::new();
    if let Some(ref sent) = sent_folder {
        match sanitize_quoted(sent) {
            Err(e) => warnings.push(format!("Sent folder name rejected: {e}")),
            Ok(esc_sent) => if let Err(e) = cmd(&mut io, "D3", &format!("EXAMINE \"{esc_sent}\"")).await {
                warnings.push(format!("IMAP EXAMINE '{sent}' failed: {e}"));
            } else {
                let since_date = (chrono::Utc::now() - chrono::Duration::days(90)).format("%d-%b-%Y").to_string();
                let srch_res = match cmd(&mut io, "D4", &format!("UID SEARCH SINCE {since_date}")).await {
                    Ok(v) => Ok(v),
                    Err(_) => cmd(&mut io, "D4", "UID SEARCH ALL").await,
                };
                match srch_res {
                    Err(e) => warnings.push(format!("IMAP Sent UID SEARCH failed: {e}")),
                    Ok((srch_lines, _)) => {
                        let mut uids = Vec::new();
                        for line in &srch_lines {
                            if let Some(rest) = line.strip_prefix("* SEARCH") {
                                for tok in rest.split_whitespace() {
                                    if let Ok(n) = tok.parse::<u64>() { uids.push(n); }
                                }
                            }
                        }
                        uids.sort_unstable();
                        if uids.len() > MAX_SENT_HEADERS { uids = uids[uids.len() - MAX_SENT_HEADERS..].to_vec(); }
                        if !uids.is_empty() {
                            let seq = uids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                            match cmd(&mut io, "D5", &format!("UID FETCH {seq} (BODY.PEEK[HEADER.FIELDS (TO CC)])")).await {
                                Err(e) => warnings.push(format!("IMAP Sent UID FETCH headers failed: {e}")),
                                Ok((hdr_lines, hdr_lits)) => {
                                    for lit in hdr_lits {
                                        for email in extract_emails_from_headers(&String::from_utf8_lossy(&lit)) { recipients.insert(email); }
                                    }
                                    for line in hdr_lines {
                                        for email in extract_emails_from_headers(&line) { recipients.insert(email); }
                                    }
                                }
                            }
                        }
                    }
                }
            },
        }
    }
    let _ = cmd(&mut io, "D9", "LOGOUT").await;
    Ok(ImapDiscoveryResult {
        sent_folder,
        spam_folder,
        sent_recipients: recipients.into_iter().collect(),
        warning: (!warnings.is_empty()).then(|| warnings.join("; ")),
    })
}

/// Best-effort discovery of `Sent` / `Spam` folders and historical `Sent` recipients.
pub async fn imap_discover_sent_and_spam(
    host: &str, port: u16, use_tls: bool, username: &str, password: &str, allow_local: bool,
) -> ImapDiscoveryResult {
    imap_discover_sent_and_spam_auth(host, port, use_tls, username, &MailCredential::Password(password.to_owned()), allow_local).await
}

pub async fn imap_discover_sent_and_spam_auth(
    host: &str,
    port: u16,
    use_tls: bool,
    username: &str,
    cred: &MailCredential,
    allow_local: bool,
) -> ImapDiscoveryResult {
    let host_owned = host.to_owned();
    let user_owned = username.to_owned();
    let cred_owned = cred.clone();
    let res = tokio::time::timeout(DISCOVERY_TIMEOUT, async move {
        if !use_tls && !allow_local {
            return Err("plaintext disabled".to_owned());
        }
        let policy = if !allow_local {
            if crate::egress::is_egress_allowlisted(&host_owned, port) {
                crate::egress::EgressPolicy::ConnectorOrLocal
            } else {
                crate::egress::EgressPolicy::PublicHttps
            }
        } else if use_tls {
            crate::egress::EgressPolicy::ConnectorOrLocal
        } else {
            crate::egress::EgressPolicy::LoopbackOnly
        };
        let tcp = crate::egress::dial_pinned_tcp(&host_owned, port, policy).await?;
        if use_tls {
            let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
            let sni_host = host_owned.trim_matches(['[', ']']).to_owned();
            let sn = ServerName::try_from(sni_host).map_err(|e| e.to_string())?;
            let stream = TlsConnector::from(tls_cfg)
                .connect(sn, tcp)
                .await
                .map_err(|e| e.to_string())?;
            run_discovery(BufReader::new(stream), &user_owned, &cred_owned).await
        } else {
            if !tcp.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
                return Err("loopback only".to_owned());
            }
            run_discovery(BufReader::new(tcp), &user_owned, &cred_owned).await
        }
    })
    .await;
    match res {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => ImapDiscoveryResult { warning: Some(e), ..ImapDiscoveryResult::default() },
        Err(_) => ImapDiscoveryResult { warning: Some("IMAP folder discovery timed out".to_owned()), ..ImapDiscoveryResult::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_german_ionos_and_gmail_folders() {
        let lines = vec![
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"".to_owned(),
            "* LIST (\\HasNoChildren \\Sent) \"/\" \"Gesendete Objekte\"".to_owned(),
            "* LIST (\\HasNoChildren \\Junk) \"/\" \"Spam\"".to_owned(),
        ];
        let (sent, spam) = classify_special_folders(&lines);
        assert_eq!(sent.as_deref(), Some("Gesendete Objekte"));
        assert_eq!(spam.as_deref(), Some("Spam"));
    }

    #[test]
    fn extracts_to_and_cc_recipients() {
        let raw = "To: \"Annika\" <Annika@Example.DE>, chef@venue.de\r\nCc: ops.lead@venue.de\r\n";
        let got = extract_emails_from_headers(raw);
        assert!(got.contains(&"annika@example.de".to_owned()));
        assert!(got.contains(&"chef@venue.de".to_owned()));
        assert!(got.contains(&"ops.lead@venue.de".to_owned()));
    }
}
