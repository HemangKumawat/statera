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
pub struct InboundImapMessage {
    pub uid: String,
    pub from_name: String,
    pub from_email: String,
    pub subject: String,
    pub message_id: String,
    pub body: String,
    pub attachments: Vec<InboundMailAttachment>,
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

/// Parse a raw RFC 5322 email byte slice into clean UTF-8 fields and archivable attachments.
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

    let body_raw = parsed
        .body_text(0)
        .map(|cow| cow.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            parsed
                .body_html(0)
                .map(|html| strip_html_to_text(&html))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();
    let body: String = body_raw.chars().take(MAX_BODY_CHARS).collect();

    let mut attachments = Vec::new();
    let mut total_att_bytes = 0_usize;
    for (idx, part) in parsed.attachments().enumerate() {
        if attachments.len() >= MAX_ATTACHMENTS_PER_EMAIL {
            break;
        }
        let content_type = part.content_type().map_or_else(
            || "application/octet-stream".to_owned(),
            |ct| {
                ct.subtype().map_or_else(
                    || ct.ctype().to_owned(),
                    |sub| format!("{}/{sub}", ct.ctype()),
                )
            },
        );
        let filename = sanitize_attachment_filename(
            part.attachment_name().unwrap_or(""),
            idx + 1,
            &content_type,
        );
        let bytes = part.contents();
        if is_archivable_attachment(&filename, &content_type, bytes.len())
            && total_att_bytes.saturating_add(bytes.len()) <= MAX_BATCH_ATTACHMENT_BYTES
        {
            total_att_bytes = total_att_bytes.saturating_add(bytes.len());
            attachments.push(InboundMailAttachment {
                filename,
                content_type,
                bytes: bytes.to_vec(),
            });
        }
    }

    if from_email.is_empty() && subject.is_empty() && body.is_empty() && attachments.is_empty() {
        return None;
    }
    Some(InboundImapMessage {
        uid,
        from_name,
        from_email,
        subject,
        message_id,
        body,
        attachments,
    })
}
