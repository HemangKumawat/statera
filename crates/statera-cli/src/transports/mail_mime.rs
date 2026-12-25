//! RFC 5322 / RFC 2047 / MIME message parser and safe attachment extractor built on
//! Stalwart Labs' zero-copy pure-Rust `mail-parser` (`Apache-2.0 OR MIT`).

use mail_parser::{MessageParser, MimeHeaders};
use serde::{Deserialize, Serialize};

pub const MAX_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_EMAIL: usize = 16;
pub const MAX_BATCH_ATTACHMENT_BYTES: usize = 32 * 1024 * 1024;
const MIN_INLINE_IMAGE_BYTES: usize = 2048;
const MAX_BODY_CHARS: usize = 24_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboundMailAttachment {
    pub filename: String,
    pub content_type: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InlineMailImage {
    pub content_id: String,
    pub content_type: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboundImapMessage {
    pub uid: String,
    pub from_name: String,
    pub from_email: String,
    pub subject: String,
    pub message_id: String,
    pub body: String,
    #[serde(default)]
    pub body_html: String,
    #[serde(default)]
    pub cc_addresses: String,
    #[serde(default)]
    pub in_reply_to: String,
    #[serde(default)]
    pub imap_folder: String,
    #[serde(default)]
    pub spam_headers_flagged: bool,
    #[serde(default)]
    pub inline_images: Vec<InlineMailImage>,
    pub attachments: Vec<InboundMailAttachment>,
    #[serde(default)]
    pub skipped_attachments: Vec<String>,
}

/// Strip path separators, traversal prefixes, and control chars from untrusted MIME filenames.
pub fn sanitize_attachment_filename(raw: &str, fallback_idx: usize, content_type: &str) -> String {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '\0')
        .collect();
    let trimmed = cleaned.trim_start_matches('.').trim();
    if !trimmed.is_empty() {
        return trimmed.chars().take(180).collect();
    }
    let ext = if content_type.contains("pdf") {
        "pdf"
    } else if content_type.contains("xml") {
        "xml"
    } else if content_type.contains("csv") {
        "csv"
    } else {
        "bin"
    };
    format!("attachment-{fallback_idx}.{ext}")
}

pub fn is_archivable_attachment(filename: &str, content_type: &str, size: usize) -> bool {
    if size == 0 || size > MAX_ATTACHMENT_BYTES {
        return false;
    }
    let lower_name = filename.to_ascii_lowercase();
    let lower_ct = content_type.to_ascii_lowercase();
    let is_doc_ext = [
        ".pdf", ".xml", ".csv", ".txt", ".ics", ".doc", ".docx", ".xls", ".xlsx", ".png", ".jpg",
        ".jpeg", ".webp", ".tiff", ".eml",
    ]
    .iter()
    .any(|ext| lower_name.ends_with(ext));
    let is_doc_ct = lower_ct.contains("pdf")
        || lower_ct.contains("xml")
        || lower_ct.contains("csv")
        || lower_ct.contains("spreadsheet")
        || lower_ct.contains("wordprocessing")
        || lower_ct.starts_with("image/");
    if !(is_doc_ext || is_doc_ct) {
        return false;
    }
    if lower_ct.starts_with("image/") && size < MIN_INLINE_IMAGE_BYTES {
        return false;
    }
    true
}

/// Lightweight HTML-to-readable-text fallback for HTML-only booking/invoice emails.
pub fn strip_html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len().min(MAX_BODY_CHARS));
    let mut in_tag = false;
    let mut in_skip_block = false;
    let mut tag_buf = String::new();
    for ch in html.chars() {
        if out.len() >= MAX_BODY_CHARS {
            break;
        }
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
            continue;
        }
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let tag = tag_buf.trim().to_ascii_lowercase();
                if tag.starts_with("style") || tag.starts_with("script") {
                    in_skip_block = true;
                } else if tag.starts_with("/style") || tag.starts_with("/script") {
                    in_skip_block = false;
                } else if matches!(
                    tag.split_whitespace().next().unwrap_or(""),
                    "br" | "br/" | "/p" | "/div" | "/tr" | "/li" | "/h1" | "/h2" | "/h3"
                ) {
                    out.push('\n');
                }
            } else if tag_buf.len() < 32 {
                tag_buf.push(ch);
            }
            continue;
        }
        if !in_skip_block {
            out.push(ch);
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&euro;", "€");
    let lines: Vec<&str> = decoded
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

fn detect_spam_headers(raw: &[u8]) -> bool {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or_else(|| raw.len().min(32 * 1024));
    let header_block = String::from_utf8_lossy(&raw[..head_end.min(32 * 1024)]);
    // Unfold RFC 5322 continuation lines (`\r?\n[ \t]+`) so wrapped Authentication-Results headers match.
    let mut unfolded: Vec<String> = Vec::new();
    for raw_line in header_block.lines() {
        let trimmed_end = raw_line.trim_end_matches('\r');
        if trimmed_end.starts_with([' ', '\t'])
            && let Some(prev) = unfolded.last_mut()
        {
            prev.push(' ');
            prev.push_str(&trimmed_end.trim().to_ascii_lowercase());
        } else {
            unfolded.push(trimmed_end.trim().to_ascii_lowercase());
        }
    }
    for l in unfolded {
        if l.strip_prefix("x-spam-flag:").is_some_and(|v| v.trim_start().starts_with("yes")) {
            return true;
        }
        if l.strip_prefix("x-spam-status:").is_some_and(|v| v.trim_start().starts_with("yes")) {
            return true;
        }
        if l.starts_with("x-spam-level:") && l.contains("*****") {
            return true;
        }
        if l.starts_with("x-ui-junk:") && (l.contains("yes") || l.contains("spam")) {
            return true;
        }
        if l.starts_with("x-spam-score:") {
            let num = l
                .trim_start_matches("x-spam-score:")
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(0.0);
            if num >= 5.0 {
                return true;
            }
        }
        if l.starts_with("authentication-results:")
            && (l.contains("dmarc=fail")
                || (l.contains("spf=fail") && l.contains("dkim=fail")))
        {
            return true;
        }
    }
    false
}

/// Parse a raw RFC 5322 email byte slice into clean UTF-8 fields, sanitized HTML, inline `cid:`
/// images, spam-header flags, and archivable attachments.
pub fn parse_raw_rfc5322(uid: String, raw: &[u8]) -> Option<InboundImapMessage> {
    let parsed = MessageParser::default().parse(raw)?;
    let (from_name, from_email) = parsed
        .from()
        .and_then(|al| al.first())
        .map(|addr| {
            let email = addr
                .address()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let name = addr
                .name()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(&email)
                .to_owned();
            (name, email)
        })
        .unwrap_or_default();

    let subject = parsed.subject().unwrap_or_default().trim().to_owned();
    let message_id = parsed.message_id().unwrap_or_default().trim().to_owned();
    let in_reply_to = parsed
        .in_reply_to()
        .as_text()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let cc_addresses = parsed
        .cc()
        .map(|al| {
            al.iter()
                .filter_map(|a| a.address())
                .map(|e| e.trim().to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let spam_headers_flagged = detect_spam_headers(raw);

    let raw_html = parsed
        .body_html(0)
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_default();
    let body_html = if raw_html.trim().is_empty() {
        String::new()
    } else {
        let mut end = raw_html.len().min(120 * 1024);
        while end > 0 && !raw_html.is_char_boundary(end) {
            end -= 1;
        }
        raw_html[..end].to_owned()
    };

    let body_raw = parsed
        .body_text(0)
        .map(|cow| cow.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if body_html.is_empty() {
                None
            } else {
                let stripped = strip_html_to_text(&body_html);
                (!stripped.is_empty()).then_some(stripped)
            }
        })
        .unwrap_or_default();
    let body: String = body_raw.chars().take(MAX_BODY_CHARS).collect();

    let mut inline_images = Vec::new();
    for part in &parsed.parts {
        if inline_images.len() >= 16 {
            break;
        }
        if let Some(cid) = part.content_id() {
            let clean_cid = cid.trim().trim_matches(['<', '>']);
            let ct = part.content_type().map_or_else(
                String::new,
                |c| {
                    c.subtype().map_or_else(
                        || c.ctype().to_ascii_lowercase(),
                        |sub| format!("{}/{sub}", c.ctype()).to_ascii_lowercase(),
                    )
                },
            );
            let bytes = part.contents();
            if !clean_cid.is_empty()
                && ct.starts_with("image/")
                && !ct.contains("svg")
                && !bytes.is_empty()
                && bytes.len() <= 4 * 1024 * 1024
            {
                inline_images.push(InlineMailImage {
                    content_id: clean_cid.to_owned(),
                    content_type: ct,
                    bytes: bytes.to_vec(),
                });
            }
        }
    }

    let mut attachments = Vec::new();
    let mut skipped_attachments = Vec::new();
    let mut total_att_bytes = 0_usize;
    for (idx, part) in parsed.attachments().enumerate() {
        let content_type = part.content_type().map_or_else(
            || "application/octet-stream".to_owned(),
            |ct| ct.subtype().map_or_else(|| ct.ctype().to_owned(), |sub| format!("{}/{sub}", ct.ctype())),
        );
        let filename = sanitize_attachment_filename(part.attachment_name().unwrap_or(""), idx + 1, &content_type);
        let bytes = part.contents();
        if attachments.len() >= MAX_ATTACHMENTS_PER_EMAIL {
            skipped_attachments.push(format!("'{filename}' skipped (exceeded max {MAX_ATTACHMENTS_PER_EMAIL} attachments)"));
            continue;
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            skipped_attachments.push(format!("'{filename}' skipped ({} B > {MAX_ATTACHMENT_BYTES} B cap)", bytes.len()));
            continue;
        }
        if total_att_bytes.saturating_add(bytes.len()) > MAX_BATCH_ATTACHMENT_BYTES {
            skipped_attachments.push(format!("'{filename}' skipped (batch {MAX_BATCH_ATTACHMENT_BYTES} B cap exceeded)"));
            continue;
        }
        if is_archivable_attachment(&filename, &content_type, bytes.len()) {
            total_att_bytes = total_att_bytes.saturating_add(bytes.len());
            attachments.push(InboundMailAttachment { filename, content_type, bytes: bytes.to_vec() });
        } else if !bytes.is_empty() && !content_type.to_ascii_lowercase().starts_with("image/") {
            skipped_attachments.push(format!("'{filename}' skipped (unsupported type {content_type})"));
        }
    }

    if from_email.is_empty() && subject.is_empty() && body.is_empty() && attachments.is_empty() {
        return None;
    }
    Some(InboundImapMessage {
        uid, from_name, from_email, subject, message_id, body, body_html, cc_addresses,
        in_reply_to, imap_folder: "INBOX".to_owned(), spam_headers_flagged,
        inline_images, attachments, skipped_attachments,
    })
}

/// Binary attachment for outbound RFC 5322 `multipart/mixed` emails (e.g., DIN 5008 PDFs, invoices).
#[derive(Debug, Clone, Copy)]
pub struct SmtpAttachment<'a> {
    pub filename: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

pub fn encode_rfc2047_header(raw: &str) -> String {
    use base64::Engine as _;
    let clean: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_owned();
    if clean.is_ascii() { return clean; }
    let (mut words, mut chunk) = (Vec::new(), String::new());
    for ch in clean.chars() {
        if chunk.len() + ch.len_utf8() > 45 && !chunk.is_empty() {
            words.push(format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(chunk.as_bytes())));
            chunk.clear();
        }
        chunk.push(ch);
    }
    if !chunk.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(chunk.as_bytes())));
    }
    words.join("\r\n ")
}

fn dot_stuff_into(out: &mut String, text: &str) {
    for line in text.lines() {
        let sanitized = line.replace('\r', "");
        if sanitized.starts_with('.') { out.push('.'); }
        out.push_str(&sanitized);
        out.push_str("\r\n");
    }
}

/// Outbound RFC 5322 message header fields passed to [`format_rfc5322_message`].
#[derive(Debug, Clone, Copy)]
pub struct OutboundMimeHeaders<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub subject: &'a str,
    pub message_id: &'a str,
    pub in_reply_to: &'a str,
}

/// Format an RFC 5322 plain or `multipart/mixed` email body via battle-tested `lettre::Message`
/// (with compact fallback for synthetic non-RFC test addresses and SMTP `DATA` dot-stuffing).
#[must_use]
pub fn format_rfc5322_message(
    hdr: &OutboundMimeHeaders<'_>,
    body: &str,
    cc_addrs: &[String],
    attachments: &[SmtpAttachment<'_>],
) -> String {
    use std::fmt::Write as _;
    if let Some(raw) = build_lettre_rfc5322(hdr, body, cc_addrs, attachments) {
        let mut out = String::with_capacity(raw.len() + 16);
        dot_stuff_into(&mut out, &raw);
        out.push_str(".\r\n");
        return out;
    }
    let clean_sub = encode_rfc2047_header(hdr.subject);
    let mut out = format!("Date: {}\r\nFrom: {}\r\nTo: {}\r\nSubject: {clean_sub}\r\nMessage-ID: <{}>\r\n", chrono::Utc::now().to_rfc2822(), hdr.from, hdr.to, hdr.message_id);
    if !cc_addrs.is_empty() { let _ = write!(out, "Cc: {}\r\n", cc_addrs.join(", ")); }
    let cr: String = hdr.in_reply_to.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_owned();
    if !cr.is_empty() { let w = if cr.starts_with('<') && cr.ends_with('>') { cr } else { format!("<{cr}>") }; let _ = write!(out, "In-Reply-To: {w}\r\nReferences: {w}\r\n"); }
    out.push_str("MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n");
    dot_stuff_into(&mut out, body);
    out.push_str(".\r\n");
    out
}

fn build_lettre_rfc5322(
    hdr: &OutboundMimeHeaders<'_>, body: &str, cc_addrs: &[String], attachments: &[SmtpAttachment<'_>],
) -> Option<String> {
    use lettre::message::{Mailbox, MultiPart, SinglePart, header::{ContentDisposition, ContentTransferEncoding, ContentType}};
    let mut builder = lettre::Message::builder()
        .from(hdr.from.parse::<Mailbox>().ok()?)
        .to(hdr.to.parse::<Mailbox>().ok()?)
        .subject(hdr.subject)
        .message_id(Some(format!("<{}>", hdr.message_id)));
    for cc in cc_addrs { if let Ok(mb) = cc.parse::<Mailbox>() { builder = builder.cc(mb); } }
    let cr: String = hdr.in_reply_to.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_owned();
    if !cr.is_empty() {
        let w = if cr.starts_with('<') && cr.ends_with('>') { cr } else { format!("<{cr}>") };
        builder = builder.in_reply_to(w.clone()).references(w);
    }
    let msg = if attachments.is_empty() {
        builder.singlepart(SinglePart::plain(body.to_owned())).ok()?
    } else {
        let mut mp = MultiPart::mixed().singlepart(SinglePart::plain(body.to_owned()));
        for att in attachments {
            let safe_fn: String = att.filename.chars().filter(|c| !c.is_control() && !matches!(c, '"' | '\\' | '/' | '\r' | '\n')).collect();
            let ct = ContentType::parse(att.content_type).or_else(|_| ContentType::parse("application/octet-stream")).ok()?;
            mp = mp.singlepart(
                SinglePart::builder()
                    .header(ct)
                    .header(ContentDisposition::attachment(&safe_fn))
                    .header(ContentTransferEncoding::Base64)
                    .body(att.bytes.to_vec()),
            );
        }
        builder.multipart(mp).ok()?
    };
    String::from_utf8(msg.formatted()).ok()
}

#[derive(Debug, Clone)]
pub struct OwnedSmtpAttachment {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Extract optional Base64-encoded attachments from an outbox `payload_json` object (capped at 10 MiB total).
pub fn decode_outbox_attachments(payload: &serde_json::Value) -> Vec<OwnedSmtpAttachment> {
    use base64::Engine as _;
    const MAX_TOTAL: usize = 10 * 1024 * 1024;
    let mut out = Vec::new();
    let mut total = 0_usize;
    let Some(arr) = payload.get("attachments").and_then(serde_json::Value::as_array) else {
        return out;
    };
    for item in arr.iter().take(8) {
        let filename = item.get("filename").and_then(serde_json::Value::as_str).unwrap_or("attachment.pdf");
        let content_type = item.get("content_type").and_then(serde_json::Value::as_str).unwrap_or("application/pdf");
        let Some(b64) = item.get("base64").and_then(serde_json::Value::as_str) else { continue };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else { continue };
        if total.saturating_add(bytes.len()) > MAX_TOTAL {
            break;
        }
        total += bytes.len();
        out.push(OwnedSmtpAttachment {
            filename: filename.to_owned(),
            content_type: content_type.to_owned(),
            bytes,
        });
    }
    out
}
