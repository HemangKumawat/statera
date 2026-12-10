//! Native pure-Rust async `SMTP` (RFC 5321 plaintext / `STARTTLS` / implicit `TLS 1.3`)
//! and `IMAP` (RFC 3501 plaintext / implicit `IMAPS`) clients built directly over
//! `tokio::net::TcpStream` + `tokio-rustls` (`aws-lc-rs` `X25519MLKEM768`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use statera_pqc::build_tls13_pqc_client_config;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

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
    tcp.peer_addr().is_ok_and(|a| match a.ip() {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0xC0) == 64)
        }
        std::net::IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboundImapMessage {
    pub uid: String,
    pub from_email: String,
    pub subject: String,
    pub message_id: String,
    pub body: String,
}

async fn read_smtp_reply<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0_u16;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("SMTP read failed: {e}"))?;
        if n == 0 {
            return Err("SMTP connection closed unexpectedly".to_owned());
        }
        full.push_str(&line);
        if line.len() >= 4 {
            if let Ok(c) = line[..3].parse::<u16>() {
                code = c;
            }
            if line.as_bytes()[3] == b' ' {
                break;
            }
        } else {
            break;
        }
    }
    Ok((code, full.trim().to_owned()))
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
        return Err(format!("SMTP {label} rejected ({code}): {reply}"));
    }
    Ok(reply)
}

fn format_rfc5322_body(env: &SmtpEnvelope<'_>) -> String {
    let clean_sub = env.subject.replace(['\r', '\n'], " ");
    let mut out = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nMessage-ID: <{}>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n",
        env.from, env.to, clean_sub, env.message_id
    );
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
    already_greeted: bool,
) -> Result<String, String> {
    if already_greeted {
        let _ = smtp_cmd(&mut io, "EHLO statera.local", "EHLO", 2).await?;
    } else {
        let (code, banner) = read_smtp_reply(&mut io).await?;
        if code != 220 {
            return Err(format!("SMTP banner rejected ({code}): {banner}"));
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
    let _ = smtp_cmd(&mut io, "DATA", "DATA", 3).await?;

    let payload = format_rfc5322_body(env);
    io.get_mut()
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("SMTP DATA write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP DATA flush failed: {e}"))?;
    let (data_code, data_reply) = read_smtp_reply(&mut io).await?;
    if data_code / 100 != 2 {
        return Err(format!("SMTP DATA rejected ({data_code}): {data_reply}"));
    }
    let _ = smtp_cmd(&mut io, "QUIT", "QUIT", 2).await;
    Ok(format!("<{}>", env.message_id))
}

/// Send an email via native async SMTP (`STARTTLS` / implicit `TLS 1.3 X25519MLKEM768`,
/// or local-relay plaintext only when `tls_mode == "none"` and peer is loopback/private).
pub async fn smtp_send_mail(env: &SmtpEnvelope<'_>) -> Result<String, String> {
    validate_envelope_addr("from", env.from)?;
    validate_envelope_addr("to", env.to)?;
    validate_envelope_addr("message_id", env.message_id)?;
    let mode = MailTls::parse(env.tls_mode)?;

    let addr = format!("{}:{}", env.host, env.port);
    let tcp = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("SMTP connect {addr} failed: {e}"))?;

    match mode {
        MailTls::Implicit => {
            let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
            let server_name = ServerName::try_from(env.host.to_owned())
                .map_err(|e| format!("invalid SMTP TLS host {}: {e}", env.host))?;
            let tls_stream = TlsConnector::from(tls_cfg)
                .connect(server_name, tcp)
                .await
                .map_err(|e| format!("SMTPS handshake failed: {e}"))?;
            run_smtp_dialog(BufReader::new(tls_stream), env, false).await
        }
        MailTls::StartTls => {
            let mut io = BufReader::new(tcp);
            let (code, banner) = read_smtp_reply(&mut io).await?;
            if code != 220 {
                return Err(format!("SMTP banner rejected ({code}): {banner}"));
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
            run_smtp_dialog(BufReader::new(tls_stream), env, true).await
        }
        MailTls::Plain => {
            if !env.username.is_empty() && !plaintext_peer_allowed(&tcp) {
                return Err(
                    "refusing plaintext SMTP AUTH to public internet host (use starttls or implicit)"
                        .to_owned(),
                );
            }
            run_smtp_dialog(BufReader::new(tcp), env, false).await
        }
    }
}

async fn imap_send_and_read<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    tag: &str,
    cmd: &str,
    label: &str,
) -> Result<Vec<String>, String> {
    io.get_mut()
        .write_all(format!("{tag} {cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("IMAP {label} write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("IMAP {label} flush failed: {e}"))?;
    let mut lines = Vec::new();
    let ok_prefix = format!("{tag} OK");
    let bad_prefix = format!("{tag} BAD");
    let no_prefix = format!("{tag} NO");
    loop {
        let mut line = String::new();
        let n = io
            .read_line(&mut line)
            .await
            .map_err(|e| format!("IMAP {label} read failed: {e}"))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_owned();
        if trimmed.starts_with(&ok_prefix) {
            break;
        }
        if trimmed.starts_with(&bad_prefix) || trimmed.starts_with(&no_prefix) {
            return Err(format!("IMAP command '{label}' rejected: {trimmed}"));
        }
        lines.push(trimmed);
    }
    Ok(lines)
}

fn extract_email_addr(raw: &str) -> String {
    if let (Some(l), Some(r)) = (raw.find('<'), raw.find('>'))
        && r > l + 1
    {
        return raw[l + 1..r].trim().to_ascii_lowercase();
    }
    raw.trim().to_ascii_lowercase()
}

async fn run_imap_sync<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: BufReader<S>,
    username: &str,
    password: &str,
    limit: usize,
) -> Result<Vec<InboundImapMessage>, String> {
    let mut greet = String::new();
    let _ = io
        .read_line(&mut greet)
        .await
        .map_err(|e| format!("IMAP greeting failed: {e}"))?;
    if !greet.contains("OK") {
        return Err(format!("unexpected IMAP greeting: {greet}"));
    }
    let esc_user = username.replace('\\', "\\\\").replace('"', "\\\"");
    let esc_pass = password.replace('\\', "\\\\").replace('"', "\\\"");
    let _ = imap_send_and_read(
        &mut io,
        "A1",
        &format!("LOGIN \"{esc_user}\" \"{esc_pass}\""),
        "LOGIN",
    )
    .await?;
    let _ = imap_send_and_read(&mut io, "A2", "SELECT INBOX", "SELECT INBOX").await?;
    let search_lines = imap_send_and_read(&mut io, "A3", "SEARCH UNSEEN", "SEARCH UNSEEN").await?;

    let mut uids = Vec::new();
    for line in search_lines {
        if let Some(rest) = line.strip_prefix("* SEARCH") {
            for tok in rest.split_whitespace() {
                if tok.chars().all(|c| c.is_ascii_digit()) {
                    uids.push(tok.to_owned());
                }
            }
        }
    }

    let mut messages = Vec::new();
    for (idx, uid) in uids.into_iter().take(limit.max(1)).enumerate() {
        let tag = format!("F{}", idx + 1);
        let fetched = imap_send_and_read(
            &mut io,
            &tag,
            &format!("FETCH {uid} (BODY.PEEK[HEADER.FIELDS (FROM SUBJECT MESSAGE-ID)] BODY.PEEK[TEXT])"),
            "FETCH",
        )
        .await?;
        let mut from_email = String::new();
        let mut subject = String::new();
        let mut message_id = String::new();
        let mut body_lines = Vec::new();
        let mut in_body = false;
        for l in fetched {
            if l.starts_with("* ") || l == ")" {
                continue;
            }
            if let Some(v) = l.strip_prefix("From:").or_else(|| l.strip_prefix("FROM:")) {
                from_email = extract_email_addr(v);
            } else if let Some(v) = l
                .strip_prefix("Subject:")
                .or_else(|| l.strip_prefix("SUBJECT:"))
            {
                v.trim().clone_into(&mut subject);
            } else if let Some(v) = l
                .strip_prefix("Message-ID:")
                .or_else(|| l.strip_prefix("Message-Id:"))
            {
                v.trim().clone_into(&mut message_id);
            } else if l.is_empty() {
                in_body = true;
            } else if in_body || (!l.contains(':') && !l.starts_with("BODY[")) {
                body_lines.push(l);
            }
        }
        if !from_email.is_empty() || !body_lines.is_empty() {
            messages.push(InboundImapMessage {
                uid,
                from_email,
                subject,
                message_id,
                body: body_lines.join("\n").trim().to_owned(),
            });
        }
    }
    let _ = imap_send_and_read(&mut io, "A9", "LOGOUT", "LOGOUT").await;
    Ok(messages)
}

/// Fetch `UNSEEN` inbound emails via native async IMAP (implicit `TLS 1.3`, or local plaintext).
pub async fn imap_fetch_unseen(
    host: &str,
    port: u16,
    use_tls: bool,
    username: &str,
    password: &str,
    limit: usize,
) -> Result<Vec<InboundImapMessage>, String> {
    let addr = format!("{host}:{port}");
    let tcp = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("IMAP connect {addr} failed: {e}"))?;
    if use_tls {
        let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
        let server_name = ServerName::try_from(host.to_owned())
            .map_err(|e| format!("invalid IMAP TLS host {host}: {e}"))?;
        let tls_stream = TlsConnector::from(tls_cfg)
            .connect(server_name, tcp)
            .await
            .map_err(|e| format!("IMAPS handshake failed: {e}"))?;
        run_imap_sync(BufReader::new(tls_stream), username, password, limit).await
    } else {
        if !plaintext_peer_allowed(&tcp) {
            return Err("refusing plaintext IMAP LOGIN to public internet host (enable TLS)".to_owned());
        }
        run_imap_sync(BufReader::new(tcp), username, password, limit).await
    }
}
