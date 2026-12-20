//! Pure-Rust `#![forbid(unsafe_code)]` HTML email sanitizer, `cid:` inline image rewriter,
//! tracking-pixel stripper, and RFC 5322 subject/thread-key normalizer.

#![forbid(unsafe_code)]

const MAX_EMAIL_HTML_BYTES: usize = 120 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedEmailHtml {
    pub html: String,
    pub has_remote_images: bool,
    pub remote_image_count: usize,
    pub stripped_trackers: usize,
}

/// Percent-encode a string for safe embedding in query params or `cid` URL segments.
#[must_use]
pub fn url_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            let hi = b >> 4;
            let lo = b & 0x0f;
            out.push(hex_nibble(hi));
            out.push(hex_nibble(lo));
        }
    }
    out
}

fn hex_nibble(n: u8) -> char {
    match n {
        0..=9 => char::from(b'0' + n),
        _ => char::from(b'A' + (n - 10)),
    }
}

/// Normalize an email subject for thread grouping by stripping `Re:`, `Aw:`, `Fwd:`, `Wg:` prefixes.
#[must_use]
pub fn normalize_email_subject(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let low = s.to_ascii_lowercase();
        let stripped = [
            "re:", "aw:", "antwort:", "fwd:", "fw:", "wg:", "weiterleitung:", "sv:", "ref:",
        ]
        .iter()
        .find_map(|prefix| {
            if low.starts_with(prefix) {
                Some(s[prefix.len()..].trim_start())
            } else {
                None
            }
        });
        match stripped {
            Some(next) if next.len() < s.len() => s = next,
            _ => break,
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Deterministic thread key grouping email messages by `In-Reply-To` or normalized subject + contact.
#[must_use]
pub fn compute_email_thread_key(contact_id: u64, subject: &str, in_reply_to: &str) -> String {
    let norm = normalize_email_subject(subject).to_ascii_lowercase();
    if !norm.is_empty() {
        let slug: String = norm
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
            .take(72)
            .collect();
        let clean = slug.split_whitespace().collect::<Vec<_>>().join("-");
        if !clean.is_empty() {
            return format!("subj:{clean}");
        }
    }
    let reply = in_reply_to.trim().trim_matches(['<', '>']);
    if !reply.is_empty() {
        return format!("ref:{}", reply.chars().take(72).collect::<String>());
    }
    format!("contact:{contact_id}")
}

fn is_tracker_url(url_lower: &str) -> bool {
    const TRACKER_FRAGMENTS: &[&str] = &[
        "/open?",
        "/open.gif",
        "/pixel",
        "1x1",
        "track.php",
        "tracking/open",
        "mailtrack.",
        "readreceipt",
        "open-track",
        "beacon.gif",
        "wf/open",
        "/t/o/",
        "list-manage.com/track/open",
        "sendgrid.net/wf/open",
        "mandrillapp.com/track/open",
        "hubspotlinks.com",
    ];
    TRACKER_FRAGMENTS.iter().any(|f| url_lower.contains(f))
}

fn is_tiny_dimension_attr(attrs_lower: &str) -> bool {
    for pat in [
        "width=\"1\"",
        "width='1'",
        "width=1 ",
        "width=\"0\"",
        "width='0'",
        "height=\"1\"",
        "height='1'",
        "height=1 ",
        "height=\"0\"",
        "height='0'",
        "width:1px",
        "width: 1px",
        "height:1px",
        "height: 1px",
        "display:none",
        "display: none",
    ] {
        if attrs_lower.contains(pat) {
            return true;
        }
    }
    false
}

fn sanitize_style_value(raw: &str) -> String {
    let low = raw.to_ascii_lowercase();
    if low.contains("expression(")
        || low.contains("javascript:")
        || low.contains("vbscript:")
        || low.contains("@import")
        || low.contains("url(")
        || low.contains("position:fixed")
        || low.contains("position: fixed")
    {
        return String::new();
    }
    raw.chars().filter(|c| !c.is_control()).take(512).collect()
}

fn parse_tag_attrs(raw_attrs: &str) -> Vec<(String, String)> {
    let bytes = raw_attrs.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = raw_attrs[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let vstart = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                raw_attrs[vstart..i].clone_into(&mut val);
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let vstart = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                raw_attrs[vstart..i].clone_into(&mut val);
            }
        }
        if !name.is_empty() {
            out.push((name, val));
        }
    }
    out
}

fn escape_attr_val(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn allowed_tag(name: &str) -> bool {
    matches!(
        name,
        "a" | "abbr" | "b" | "blockquote" | "br" | "caption" | "center" | "code" | "col"
            | "colgroup" | "dd" | "del" | "div" | "dl" | "dt" | "em" | "font" | "h1" | "h2"
            | "h3" | "h4" | "h5" | "h6" | "hr" | "i" | "img" | "ins" | "li" | "mark" | "ol"
            | "p" | "pre" | "q" | "s" | "small" | "span" | "strong" | "sub" | "sup" | "table"
            | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr" | "u" | "ul"
    )
}

fn skip_block_tag(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "iframe" | "object" | "embed" | "applet" | "form" | "svg"
            | "math" | "noscript" | "template" | "head" | "title"
    )
}

/// Sanitize untrusted HTML email markup for safe sandboxed iframe display.
///
/// - Strips active tags (`script`, `iframe`, `object`, `form`, `style`, `svg`, etc.) and `on*=` attrs.
/// - Rewrites `cid:<id>` images to `/api/v3/inbox/messages/{message_id}/cid/{encoded}` (`'self'`).
/// - Strips `1x1`/`0x0` open-tracking pixels & known tracker domains.
/// - Blocks remote `https://` images unless `proxy_url_builder` is `Some(...)`, in which case
///   they rewrite cleanly to the privacy-stripping `'self'` image proxy.
#[must_use]
pub fn sanitize_email_html(
    raw_html: &str,
    message_id: u64,
    proxy_url_builder: Option<&dyn Fn(&str) -> String>,
) -> SanitizedEmailHtml {
    let bounded = if raw_html.len() > MAX_EMAIL_HTML_BYTES {
        let mut end = MAX_EMAIL_HTML_BYTES;
        while end > 0 && !raw_html.is_char_boundary(end) {
            end -= 1;
        }
        &raw_html[..end]
    } else {
        raw_html
    };

    let mut out = String::with_capacity(bounded.len().min(32 * 1024));
    let mut has_remote_images = false;
    let mut remote_image_count = 0_usize;
    let mut stripped_trackers = 0_usize;
    let mut skip_until: Option<String> = None;

    let bytes = bounded.as_bytes();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let Some(lt_rel) = bounded[pos..].find('<') else {
            if skip_until.is_none() {
                out.push_str(&bounded[pos..]);
            }
            break;
        };
        let lt = pos + lt_rel;
        if skip_until.is_none() && lt > pos {
            out.push_str(&bounded[pos..lt]);
        }
        if bounded[lt..].starts_with("<!--") {
            if let Some(end_rel) = bounded[lt + 4..].find("-->") {
                pos = lt + 4 + end_rel + 3;
                continue;
            }
            break;
        }
        let Some(gt_rel) = bounded[lt + 1..].find('>') else {
            break;
        };
        let gt = lt + 1 + gt_rel;
        let inner = bounded[lt + 1..gt].trim();
        pos = gt + 1;

        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            continue;
        }
        let is_close = inner.starts_with('/');
        let rest = if is_close { inner[1..].trim_start() } else { inner };
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(rest.len());
        let tag_name = rest[..name_end].to_ascii_lowercase();
        let attr_str = rest[name_end..].trim();

        if let Some(ref skipping) = skip_until {
            if is_close && tag_name == *skipping {
                skip_until = None;
            }
            continue;
        }
        if !is_close && skip_block_tag(&tag_name) && !inner.ends_with('/') {
            skip_until = Some(tag_name);
            continue;
        }
        if !allowed_tag(&tag_name) {
            continue;
        }
        if is_close {
            out.push_str("</");
            out.push_str(&tag_name);
            out.push('>');
            continue;
        }

        let attrs = parse_tag_attrs(attr_str);
        if tag_name == "img" {
            let attr_low = attr_str.to_ascii_lowercase();
            let raw_src = attrs
                .iter()
                .find(|(k, _)| k == "src")
                .map_or("", |(_, v)| v.trim());
            let src_low = raw_src.to_ascii_lowercase();
            if is_tiny_dimension_attr(&attr_low) || is_tracker_url(&src_low) {
                stripped_trackers += 1;
                continue;
            }
            let alt = attrs
                .iter()
                .find(|(k, _)| k == "alt")
                .map_or("", |(_, v)| v.as_str());
            let resolved_src = if let Some(cid) = raw_src
                .strip_prefix("cid:")
                .or_else(|| raw_src.strip_prefix("CID:"))
            {
                let clean_cid = cid.trim().trim_matches(['<', '>']);
                if clean_cid.is_empty() {
                    continue;
                }
                format!(
                    "/api/v3/inbox/messages/{message_id}/cid/{}",
                    url_encode_component(clean_cid)
                )
            } else if src_low.starts_with("data:image/") && !src_low.starts_with("data:image/svg") {
                raw_src.to_owned()
            } else if src_low.starts_with("https://") || src_low.starts_with("http://") {
                has_remote_images = true;
                remote_image_count += 1;
                if let Some(builder) = proxy_url_builder {
                    builder(raw_src)
                } else {
                    String::new()
                }
            } else {
                continue;
            };
            if resolved_src.is_empty() {
                if !alt.trim().is_empty() {
                    out.push_str("<span class=\"statera-blocked-img\">[Image: ");
                    out.push_str(&escape_attr_val(alt.trim()));
                    out.push_str("]</span>");
                }
                continue;
            }
            out.push_str("<img src=\"");
            out.push_str(&escape_attr_val(&resolved_src));
            out.push('"');
            if !alt.is_empty() {
                out.push_str(" alt=\"");
                out.push_str(&escape_attr_val(alt));
                out.push('"');
            }
            out.push_str(" loading=\"lazy\" style=\"max-width:100%;height:auto;border-radius:6px\">");
            continue;
        }

        out.push('<');
        out.push_str(&tag_name);
        for (k, v) in attrs {
            if k.starts_with("on") || k == "srcdoc" || k == "formaction" {
                continue;
            }
            match (tag_name.as_str(), k.as_str()) {
                ("a", "href") => {
                    let vl = v.trim().to_ascii_lowercase();
                    if vl.starts_with("https://")
                        || vl.starts_with("http://")
                        || vl.starts_with("mailto:")
                        || vl.starts_with("tel:")
                    {
                        out.push_str(" href=\"");
                        out.push_str(&escape_attr_val(v.trim()));
                        out.push_str("\" target=\"_blank\" rel=\"noopener noreferrer\"");
                    }
                }
                (_, "style") => {
                    let clean = sanitize_style_value(&v);
                    if !clean.is_empty() {
                        out.push_str(" style=\"");
                        out.push_str(&escape_attr_val(&clean));
                        out.push('"');
                    }
                }
                (_, "colspan" | "rowspan" | "align" | "valign" | "bgcolor" | "color" | "width" | "cellpadding" | "cellspacing" | "border") => {
                    let clean: String = v
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '%' | '-' | ' '))
                        .take(32)
                        .collect();
                    if !clean.is_empty() {
                        out.push(' ');
                        out.push_str(&k);
                        out.push_str("=\"");
                        out.push_str(&clean);
                        out.push('"');
                    }
                }
                _ => {}
            }
        }
        out.push('>');
    }

    SanitizedEmailHtml {
        html: out,
        has_remote_images,
        remote_image_count,
        stripped_trackers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_xss_and_trackers_and_rewrites_cid_and_proxy() {
        let raw = r#"<html><head><script>alert(1)</script></head><body>
            <p onclick="evil()">Hello <a href="javascript:alert(1)">bad</a>
            <a href="https://example.org/menu">Menu</a></p>
            <img src="cid:logo@venue.de" alt="Logo">
            <img src="https://cdn.example.org/dish.jpg" alt="Dish">
            <img src="https://track.example.org/open.gif" width="1" height="1">
            <iframe src="https://evil.example"></iframe>
        </body></html>"#;

        let blocked = sanitize_email_html(raw, 42, None);
        assert!(!blocked.html.contains("script"));
        assert!(!blocked.html.contains("alert(1)"));
        assert!(!blocked.html.contains("onclick"));
        assert!(!blocked.html.contains("javascript:"));
        assert!(!blocked.html.contains("iframe"));
        assert!(blocked.html.contains("/api/v3/inbox/messages/42/cid/logo%40venue.de"));
        assert!(blocked.has_remote_images);
        assert_eq!(blocked.remote_image_count, 1);
        assert_eq!(blocked.stripped_trackers, 1);
        assert!(!blocked.html.contains("https://cdn.example.org/dish.jpg"));

        let proxied = sanitize_email_html(
            raw,
            42,
            Some(&|u| format!("/api/v3/inbox/image-proxy?url={}", url_encode_component(u))),
        );
        assert!(proxied.html.contains("/api/v3/inbox/image-proxy?url=https%3A%2F%2Fcdn.example.org%2Fdish.jpg"));
        assert_eq!(proxied.stripped_trackers, 1);
    }

    #[test]
    fn normalizes_german_and_english_reply_subjects() {
        assert_eq!(normalize_email_subject("Re: Aw: Privatfeier 40 Personen"), "Privatfeier 40 Personen");
        assert_eq!(normalize_email_subject("WG: Fwd: Angebot Hochzeit"), "Angebot Hochzeit");
        assert_eq!(
            compute_email_thread_key(7, "Re: Privatfeier 40p", ""),
            compute_email_thread_key(7, "Aw: Privatfeier 40p", "")
        );
    }
}
