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

#[derive(Debug, Clone)]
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
    expected_prefix: u16,
) -> Result<String, String> {
    stream
        .get_mut()
        .write_all(format!("{cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("SMTP write failed: {e}"))?;
    stream
        .get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP flush failed: {e}"))?;
    let (code, reply) = read_smtp_reply(stream).await?;
    if code / 100 != expected_prefix {
        return Err(format!("SMTP {cmd} rejected ({code}): {reply}"));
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
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line.trim_end_matches('\r'));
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
        let _ = smtp_cmd(&mut io, "EHLO statera.local", 2).await?;
    } else {
        let (code, banner) = read_smtp_reply(&mut io).await?;
        if code != 220 {
            return Err(format!("SMTP banner rejected ({code}): {banner}"));
        }
        let _ = smtp_cmd(&mut io, "EHLO statera.local", 2).await?;
    }

    if !env.username.is_empty() {
        let auth_raw = format!("\0{}\0{}", env.username, env.password);
        let auth_b64 = B64.encode(auth_raw.as_bytes());
        let _ = smtp_cmd(&mut io, &format!("AUTH PLAIN {auth_b64}"), 2).await?;
    }
    let _ = smtp_cmd(&mut io, &format!("MAIL FROM:<{}>", env.from), 2).await?;
    let _ = smtp_cmd(&mut io, &format!("RCPT TO:<{}>", env.to), 2).await?;
    let _ = smtp_cmd(&mut io, "DATA", 3).await?;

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
    let _ = smtp_cmd(&mut io, "QUIT", 2).await;
    Ok(format!("<{}>", env.message_id))
}

/// Send an email via native async SMTP (plaintext, `STARTTLS`, or implicit `TLS 1.3`).
pub async fn smtp_send_mail(env: &SmtpEnvelope<'_>) -> Result<String, String> {
    let addr = format!("{}:{}", env.host, env.port);
    let tcp = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("SMTP connect {addr} failed: {e}"))?;

    match env.tls_mode.to_ascii_lowercase().as_str() {
        "implicit" | "smtps" | "tls" => {
            let tls_cfg = build_tls13_pqc_client_config().map_err(|e| e.to_string())?;
            let server_name = ServerName::try_from(env.host.to_owned())
                .map_err(|e| format!("invalid SMTP TLS host {}: {e}", env.host))?;
            let tls_stream = TlsConnector::from(tls_cfg)
                .connect(server_name, tcp)
                .await
                .map_err(|e| format!("SMTPS handshake failed: {e}"))?;
            run_smtp_dialog(BufReader::new(tls_stream), env, false).await
        }
        "starttls" => {
            let mut io = BufReader::new(tcp);
            let (code, banner) = read_smtp_reply(&mut io).await?;
            if code != 220 {
                return Err(format!("SMTP banner rejected ({code}): {banner}"));
            }
            let _ = smtp_cmd(&mut io, "EHLO statera.local", 2).await?;
            let _ = smtp_cmd(&mut io, "STARTTLS", 2).await?;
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
        _ => run_smtp_dialog(BufReader::new(tcp), env, false).await,
    }
}

async fn imap_send_and_read<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    tag: &str,
    cmd: &str,
) -> Result<Vec<String>, String> {
    io.get_mut()
        .write_all(format!("{tag} {cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("IMAP write failed: {e}"))?;
    io.get_mut()
        .flush()
        .await
        .map_err(|e| format!("IMAP flush failed: {e}"))?;
    let mut lines = Vec::new();
    let ok_prefix = format!("{tag} OK");
    let bad_prefix = format!("{tag} BAD");
    let no_prefix = format!("{tag} NO");
    loop {
        let mut line = String::new();
        let n = io
            .read_line(&mut line)
            .await
            .map_err(|e| format!("IMAP read failed: {e}"))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_owned();
        if trimmed.starts_with(&ok_prefix) {
            break;
        }
        if trimmed.starts_with(&bad_prefix) || trimmed.starts_with(&no_prefix) {
            return Err(format!("IMAP command '{cmd}' rejected: {trimmed}"));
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
    let esc_user = username.replace('"', "\\\"");
    let esc_pass = password.replace('"', "\\\"");
    let _ = imap_send_and_read(&mut io, "A1", &format!("LOGIN \"{esc_user}\" \"{esc_pass}\""))
        .await?;
    let _ = imap_send_and_read(&mut io, "A2", "SELECT INBOX").await?;
    let search_lines = imap_send_and_read(&mut io, "A3", "SEARCH UNSEEN").await?;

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
    let _ = imap_send_and_read(&mut io, "A9", "LOGOUT").await;
    Ok(messages)
}

/// Fetch `UNSEEN` inbound emails via native async IMAP (`plaintext` or implicit `TLS 1.3`).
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
        run_imap_sync(BufReader::new(tcp), username, password, limit).await
    }
}
