//! Native pure-Rust async `SMTP` (RFC 5321 plaintext / `STARTTLS` / implicit `TLS 1.3`)
//! and `IMAP` (RFC 3501 plaintext / implicit `IMAPS`) clients built directly over
//! `tokio::net::TcpStream` + `tokio-rustls` (`aws-lc-rs` `X25519MLKEM768`).

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use rustls::pki_types::ServerName;
use statera_pqc::build_tls13_pqc_client_config;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::transports::imap_client::{ImapSyncOptions, imap_sync_folder};
pub use crate::transports::mail_mime::{InboundImapMessage, InboundMailAttachment};

const MAIL_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const MAX_MAIL_LINE_BYTES: u64 = 64 * 1024;
const MAX_SMTP_REPLY_LINES: usize = 128;

async fn read_bounded_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    label: &str,
) -> Result<Option<String>, String> {
    let mut line = String::new();
    let n = reader
        .take(MAX_MAIL_LINE_BYTES + 1)
        .read_line(&mut line)
        .await
        .map_err(|e| format!("{label} read failed: {e}"))?;
    if n == 0 {
        return Ok(None);
    }
    if u64::try_from(n).unwrap_or(u64::MAX) > MAX_MAIL_LINE_BYTES {
        return Err(format!("{label} line exceeded 64 KiB cap"));
    }
    Ok(Some(line))
}

#[derive(Clone)]
pub struct SmtpEnvelope<'a> {
    pub host: &'a str,
    pub port: u16,
    pub tls_mode: &'a str, // "none" | "starttls" | "implicit"
    pub username: &'a str,
    pub password: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub message_id: &'a str,
}

impl std::fmt::Debug for SmtpEnvelope<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpEnvelope")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls_mode", &self.tls_mode)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("subject", &self.subject)
            .field("message_id", &self.message_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MailTls {
    Implicit,
    StartTls,
    Plain,
}

impl MailTls {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "implicit" | "smtps" | "imaps" | "ssl" | "tls" => Ok(Self::Implicit),
            "" | "starttls" | "auto" => Ok(Self::StartTls),
            "none" | "plain" => Ok(Self::Plain),
            other => Err(format!("unknown SMTP tls_mode '{other}' (expected implicit, starttls, or none)")),
        }
    }
}

fn validate_envelope_addr(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_control() || c == '<' || c == '>' || c == '\r' || c == '\n')
    {
        return Err(format!("invalid SMTP {label} address (control or angle chars rejected)"));
    }
    Ok(())
}

fn plaintext_peer_allowed(tcp: &TcpStream) -> bool {
    tcp.peer_addr().is_ok_and(|a| a.ip().is_loopback())
}

async fn read_smtp_reply<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0_u16;
    for _ in 0..MAX_SMTP_REPLY_LINES {
        let Some(line) = read_bounded_line(reader, "SMTP").await? else {
            return Err("SMTP connection closed unexpectedly".to_owned());
        };
        full.push_str(&line);
        if line.len() >= 4 {
            if let Ok(c) = line[..3].parse::<u16>() {
                code = c;
            }
            if line.as_bytes()[3] == b' ' {
                return Ok((code, full.trim().to_owned()));
            }
        } else {
            return Ok((code, full.trim().to_owned()));
        }
    }
    Err("SMTP reply exceeded line limit".to_owned())
}

async fn smtp_cmd<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut BufReader<S>,
    cmd: &str,
    label: &str,
    expected_prefix: u16,
) -> Result<String, String> {
    stream
        .get_mut()
        .write_all(format!("{cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("SMTP {label} write failed: {e}"))?;
    stream
        .get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP {label} flush failed: {e}"))?;
    let (code, reply) = read_smtp_reply(stream).await?;
    if code / 100 != expected_prefix {
        let _ = reply;
        return Err(format!("SMTP {label} rejected (code {code})"));
    }
    Ok(reply)
}

fn format_rfc5322_body(env: &SmtpEnvelope<'_>, cc: &str, in_reply_to: &str) -> String {
    let clean_sub = env.subject.replace(['\r', '\n'], " ");
    let clean_cc = cc.replace(['\r', '\n'], " ").trim().to_owned();
    let clean_reply = in_reply_to.replace(['\r', '\n'], "").trim().to_owned();
    let mut out = format!("From: {}\r\nTo: {}\r\n", env.from, env.to);
    if !clean_cc.is_empty() {
        let _ = write!(out, "Cc: {clean_cc}\r\n");
    }
    let _ = write!(out, "Subject: {clean_sub}\r\nMessage-ID: <{}>\r\n", env.message_id);
    if !clean_reply.is_empty() {
        let wrapped = if clean_reply.starts_with('<') && clean_reply.ends_with('>') {
            clean_reply
        } else {
            format!("<{clean_reply}>")
        };
        let _ = write!(out, "In-Reply-To: {wrapped}\r\nReferences: {wrapped}\r\n");
    }
    out.push_str("MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n");
    for line in env.body.lines() {
        let sanitized = line.replace('\r', "");
        if sanitized.starts_with('.') {
            out.push('.');
        }
        out.push_str(&sanitized);
        out.push_str("\r\n");
    }
    out.push_str(".\r\n");
    out
}

async fn run_smtp_dialog<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    env: &SmtpEnvelope<'_>,
    cc: &str,
    in_reply_to: &str,
    already_greeted: bool,
) -> Result<String, String> {
    if already_greeted {
        let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
    } else {
        let (code, _banner) = read_smtp_reply(&mut io).await?;
        if code != 220 {
            return Err(format!("SMTP banner rejected (code {code})"));
        }
        let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
    }

    if !env.username.is_empty() {
        let auth_raw = format!("\0{}\0{}", env.username, env.password);
        let auth_b64 = B64.encode(auth_raw.as_bytes());
        let _ = smtp_cmd(&mut io, &format!("AUTH PLAIN {auth_b64}"), "AUTH PLAIN", 2).await?;
    }
    let _ = smtp_cmd(&mut io, &format!("MAIL FROM:<{}>", env.from), "MAIL FROM", 2).await?;
    let _ = smtp_cmd(&mut io, &format!("RCPT TO:<{}>", env.to), "RCPT TO", 2).await?;
    for raw_cc in cc.split([',', ';']) {
        let addr = raw_cc.trim();
        if !addr.is_empty() && addr.contains('@') && validate_envelope_addr("cc", addr).is_ok() {
            let _ = smtp_cmd(&mut io, &format!("RCPT TO:<{addr}>"), "RCPT TO (CC)", 2).await?;
        }
    }
    let _ = smtp_cmd(&mut io, "DATA", "DATA", 3).await?;

    let payload = format_rfc5322_body(env, cc, in_reply_to);
    io.get_mut()
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("SMTP DATA write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP DATA flush failed: {e}"))?;
    let (data_code, _data_reply) = read_smtp_reply(&mut io).await?;
    if data_code / 100 != 2 {
        return Err(format!("SMTP DATA rejected (code {data_code})"));
    }
    let _ = smtp_cmd(&mut io, "QUIT", "QUIT", 2).await;
    Ok(format!("<{}>", env.message_id))
}

/// Validate SMTP TLS mode string; returns `Ok(true)` if plaintext (`none`/`plain`), `Ok(false)` for TLS.
pub fn validate_smtp_tls_mode(raw: &str) -> Result<bool, String> {
    Ok(MailTls::parse(raw)? == MailTls::Plain)
}

/// Send an email via native async SMTP (`STARTTLS` / implicit `TLS 1.3 X25519MLKEM768`,
/// or local-relay plaintext only when `allow_local` is true and peer is loopback).
pub async fn smtp_send_mail(env: &SmtpEnvelope<'_>) -> Result<String, String> {
    smtp_send_mail_with_policy(env, false).await
}

pub async fn smtp_send_mail_with_policy(env: &SmtpEnvelope<'_>, allow_local: bool) -> Result<String, String> {
    smtp_send_mail_with_headers(env, "", "", allow_local).await
}

/// Send an email via native async SMTP with optional RFC 5322 `Cc` and `In-Reply-To`/`References`.
pub async fn smtp_send_mail_with_headers(
    env: &SmtpEnvelope<'_>,
    cc: &str,
    in_reply_to: &str,
    allow_local: bool,
) -> Result<String, String> {
    validate_envelope_addr("from", env.from)?;
    validate_envelope_addr("to", env.to)?;
    validate_envelope_addr("message_id", env.message_id)?;
    let mode = MailTls::parse(env.tls_mode)?;
    tokio::time::timeout(MAIL_IO_TIMEOUT, async move {
        if mode == MailTls::Plain && !allow_local {
            return Err("Plaintext SMTP is disabled in production (use STARTTLS 587 or implicit TLS 465)".to_owned());
        }
        let policy = if allow_local {
            match mode {
                MailTls::Plain => crate::egress::EgressPolicy::LoopbackOnly,
                MailTls::Implicit | MailTls::StartTls => crate::egress::EgressPolicy::ConnectorOrLocal,
            }
        } else if crate::egress::is_egress_allowlisted(env.host, env.port) {
            crate::egress::EgressPolicy::ConnectorOrLocal
        } else {
            crate::egress::EgressPolicy::PublicHttps
        };
        let tcp = crate::egress::dial_pinned_tcp(env.host, env.port, policy)
            .await
            .map_err(|e| format!("SMTP egress/connect failed: {e}"))?;

        match mode {
            MailTls::Implicit => {
                let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
                let server_name = ServerName::try_from(env.host.to_owned())
                    .map_err(|e| format!("invalid SMTP TLS host {}: {e}", env.host))?;
                let tls_stream = TlsConnector::from(tls_cfg)
                    .connect(server_name, tcp)
                    .await
                    .map_err(|e| format!("SMTPS handshake failed: {e}"))?;
                run_smtp_dialog(BufReader::new(tls_stream), env, cc, in_reply_to, false).await
            }
            MailTls::StartTls => {
                let mut io = BufReader::new(tcp);
                let (code, _banner) = read_smtp_reply(&mut io).await?;
                if code != 220 {
                    return Err(format!("SMTP banner rejected (code {code})"));
                }
                let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
                let _ = smtp_cmd(&mut io, "STARTTLS", "STARTTLS", 2).await?;
                let raw_tcp = io.into_inner();
                let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
                let server_name = ServerName::try_from(env.host.to_owned())
                    .map_err(|e| format!("invalid SMTP TLS host {}: {e}", env.host))?;
                let tls_stream = TlsConnector::from(tls_cfg)
                    .connect(server_name, raw_tcp)
                    .await
                    .map_err(|e| format!("SMTP STARTTLS handshake failed: {e}"))?;
                run_smtp_dialog(BufReader::new(tls_stream), env, cc, in_reply_to, true).await
            }
            MailTls::Plain => {
                if !env.username.is_empty() && !plaintext_peer_allowed(&tcp) {
                    return Err(
                        "refusing plaintext SMTP AUTH to public internet host (use starttls or implicit)"
                            .to_owned(),
                    );
                }
                run_smtp_dialog(BufReader::new(tcp), env, cc, in_reply_to, false).await
            }
        }
    })
    .await
    .map_err(|_| "SMTP operation timed out after 30s".to_owned())?
}

async fn run_smtp_probe<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    username: &str,
    password: &str,
    already_greeted: bool,
) -> Result<String, String> {
    if already_greeted {
        let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
    } else {
        let (code, _) = read_smtp_reply(&mut io).await?;
        if code != 220 {
            return Err(format!("SMTP banner rejected (code {code})"));
        }
        let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
    }
    if !username.is_empty() {
        let auth_raw = format!("\0{username}\0{password}");
        let auth_b64 = B64.encode(auth_raw.as_bytes());
        let _ = smtp_cmd(&mut io, &format!("AUTH PLAIN {auth_b64}"), "AUTH PLAIN", 2).await?;
    }
    let _ = smtp_cmd(&mut io, "QUIT", "QUIT", 2).await;
    Ok("SMTP authentication verified (no email sent)".to_owned())
}

/// Non-destructive live SMTP handshake + authentication test (never sends a message).
pub async fn smtp_test_connection(
    host: &str,
    port: u16,
    tls_mode: &str,
    username: &str,
    password: &str,
    allow_local: bool,
) -> Result<String, String> {
    let mode = MailTls::parse(tls_mode)?;
    let host_owned = host.to_owned();
    let user_owned = username.to_owned();
    let pass_owned = password.to_owned();
    tokio::time::timeout(std::time::Duration::from_secs(20), async move {
        if mode == MailTls::Plain && !allow_local {
            return Err("Plaintext SMTP is disabled in production (use STARTTLS 587 or implicit TLS 465)".to_owned());
        }
        let policy = if allow_local {
            match mode {
                MailTls::Plain => crate::egress::EgressPolicy::LoopbackOnly,
                MailTls::Implicit | MailTls::StartTls => crate::egress::EgressPolicy::ConnectorOrLocal,
            }
        } else if crate::egress::is_egress_allowlisted(&host_owned, port) {
            crate::egress::EgressPolicy::ConnectorOrLocal
        } else {
            crate::egress::EgressPolicy::PublicHttps
        };
        let tcp = crate::egress::dial_pinned_tcp(&host_owned, port, policy)
            .await
            .map_err(|e| format!("SMTP connect failed: {e}"))?;
        match mode {
            MailTls::Implicit => {
                let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
                let server_name = ServerName::try_from(host_owned.clone())
                    .map_err(|e| format!("invalid SMTP TLS host {host_owned}: {e}"))?;
                let tls_stream = TlsConnector::from(tls_cfg)
                    .connect(server_name, tcp)
                    .await
                    .map_err(|e| format!("SMTPS handshake failed: {e}"))?;
                run_smtp_probe(BufReader::new(tls_stream), &user_owned, &pass_owned, false).await
            }
            MailTls::StartTls => {
                let mut io = BufReader::new(tcp);
                let (code, _) = read_smtp_reply(&mut io).await?;
                if code != 220 {
                    return Err(format!("SMTP banner rejected (code {code})"));
                }
                let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
                let _ = smtp_cmd(&mut io, "STARTTLS", "STARTTLS", 2).await?;
                let raw_tcp = io.into_inner();
                let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
                let server_name = ServerName::try_from(host_owned.clone())
                    .map_err(|e| format!("invalid SMTP TLS host {host_owned}: {e}"))?;
                let tls_stream = TlsConnector::from(tls_cfg)
                    .connect(server_name, raw_tcp)
                    .await
                    .map_err(|e| format!("SMTP STARTTLS handshake failed: {e}"))?;
                run_smtp_probe(BufReader::new(tls_stream), &user_owned, &pass_owned, true).await
            }
            MailTls::Plain => {
                if !user_owned.is_empty() && !plaintext_peer_allowed(&tcp) {
                    return Err("refusing plaintext SMTP AUTH to public host (use starttls or implicit)".to_owned());
                }
                run_smtp_probe(BufReader::new(tcp), &user_owned, &pass_owned, false).await
            }
        }
    })
    .await
    .map_err(|_| "SMTP connection test timed out after 20s".to_owned())?
}

/// Fetch `UNSEEN` inbound emails via native async IMAP (backward-compatible helper).
pub async fn imap_fetch_unseen(
    host: &str,
    port: u16,
    use_tls: bool,
    username: &str,
    password: &str,
    limit: usize,
) -> Result<Vec<InboundImapMessage>, String> {
    let batch = imap_sync_folder(
        host,
        port,
        use_tls,
        username,
        password,
        &ImapSyncOptions {
            folder: "INBOX".to_owned(),
            since_uid: None,
            prev_uid_validity: 0,
            backfill_days: None,
            unseen_only: true,
            limit,
            allow_local_plain: true,
        },
    )
    .await?;
    Ok(batch.messages)
}
