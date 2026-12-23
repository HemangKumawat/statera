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

fn decode_basic_html_entities(raw: &str) -> String {
    if !raw.contains('&') { return raw.to_owned(); }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let matched = [
            ("&amp;", "&"), ("&quot;", "\""), ("&#39;", "'"),
            ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"),
        ]
        .iter()
        .find(|(pat, _)| after.as_bytes().get(..pat.len()).is_some_and(|s| s.eq_ignore_ascii_case(pat.as_bytes())));
        if let Some((pat, rep)) = matched {
            out.push_str(rep);
            rest = &after[pat.len()..];
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

fn is_tiny_px_val(v: &str) -> bool {
    let low = v.trim().to_ascii_lowercase();
    let clean = low.trim_end_matches("px").trim();
    matches!(clean, "0" | "1")
}

fn is_tiny_img(attrs: &[(String, String)]) -> bool {
    for (k, v) in attrs {
        if matches!(k.as_str(), "width" | "height") && is_tiny_px_val(v) { return true; }
        if k == "style" {
            for decl in v.split(';') {
                if let Some((prop, val)) = decl.split_once(':') {
                    let p = prop.trim().to_ascii_lowercase();
                    let vl = val.trim().to_ascii_lowercase();
                    if ((p == "width" || p == "height") && is_tiny_px_val(&vl)) || (p == "display" && vl == "none") {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn sanitize_style_value(raw: &str) -> String {
    let low = raw.to_ascii_lowercase();
    if raw.contains('\\') || low.contains("/*") || low.contains("*/") || low.contains("url")
        || low.contains("image-set") || low.contains("expression") || low.contains("javascript")
        || low.contains("vbscript") || low.contains("@import")
    {
        return String::new();
    }
    let mut kept = Vec::new();
    for decl in raw.split(';') {
        let Some((p_raw, v_raw)) = decl.split_once(':') else { continue };
        let prop = p_raw.trim().to_ascii_lowercase();
        let val = v_raw.trim();
        let allowed = matches!(
            prop.as_str(),
            "color" | "background-color" | "font-size" | "font-weight" | "font-style" | "font-family"
                | "text-align" | "text-decoration" | "line-height" | "margin" | "margin-top" | "margin-bottom"
                | "margin-left" | "margin-right" | "padding" | "padding-top" | "padding-bottom" | "padding-left"
                | "padding-right" | "border" | "border-top" | "border-bottom" | "border-left" | "border-right"
                | "border-color" | "border-radius" | "width" | "max-width" | "height" | "vertical-align"
        );
        if allowed && !val.is_empty() && !val.chars().any(char::is_control) {
            kept.push(format!("{prop}:{val}"));
        }
    }
    kept.join(";").chars().take(512).collect()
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
            out.push((name, decode_basic_html_entities(&val)));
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

fn find_tag_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: u8 = 0;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote { quote = 0; }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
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
        if let Some(ref skipping) = skip_until {
            // Rawtext scan inside skipped blocks (<script>/<style>/etc.): never let JS/CSS quotes swallow the closing tag.
            let tail = &bounded[lt..];
            if let Some(after_slash) = tail.strip_prefix("</") {
                let trim_name = after_slash.trim_start();
                if trim_name.len() >= skipping.len()
                    && trim_name[..skipping.len()].eq_ignore_ascii_case(skipping)
                    && trim_name.as_bytes().get(skipping.len()).is_some_and(|&b| b == b'>' || b == b'/' || b.is_ascii_whitespace())
                    && let Some(gt_rel) = tail.find('>')
                {
                    skip_until = None; pos = lt + gt_rel + 1; continue;
                }
            }
            pos = lt + 1; continue;
        }
        if bounded[lt..].starts_with("<!--") {
            if bounded[lt..].starts_with("<!-->") { pos = lt + 5; continue; }
            if bounded[lt..].starts_with("<!--->") { pos = lt + 6; continue; }
            let after = &bounded[lt + 4..];
            let end_pos = match (after.find("-->"), after.find("--!>")) {
                (Some(a), Some(b)) => Some(if a <= b { a + 3 } else { b + 4 }),
                (Some(a), None) => Some(a + 3),
                (None, Some(b)) => Some(b + 4),
                (None, None) => None,
            };
            if let Some(rel) = end_pos { pos = lt + 4 + rel; continue; }
            break;
        }
        if !bytes.get(lt + 1).is_some_and(|&b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?')) {
            out.push_str("&lt;"); pos = lt + 1; continue;
        }
        let Some(gt) = find_tag_end(bounded, lt + 1) else { out.push_str("&lt;"); pos = lt + 1; continue; };
        let inner = bounded[lt + 1..gt].trim();
        pos = gt + 1;
        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') { continue; }
        let is_close = inner.starts_with('/');
        let rest = if is_close { inner[1..].trim_start() } else { inner };
        let name_end = rest.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(rest.len());
        let tag_name = rest[..name_end].to_ascii_lowercase();
        let attr_str = rest[name_end..].trim();
        let is_self_closing = !is_close && inner.ends_with('/');
        if !is_close && skip_block_tag(&tag_name) {
            if !is_self_closing || matches!(tag_name.as_str(), "script" | "style") { skip_until = Some(tag_name); }
            continue;
        }
        if !allowed_tag(&tag_name) { continue; }
        if is_close {
            out.push_str("</"); out.push_str(&tag_name); out.push('>');
            continue;
        }

        let attrs = parse_tag_attrs(attr_str);
        if tag_name == "img" {
            let raw_src = attrs.iter().find(|(k, _)| k == "src").map_or("", |(_, v)| v.trim());
            let raw_clean: String = raw_src.chars().filter(|c| !c.is_control() && !c.is_ascii_whitespace()).collect();
            let src_norm = raw_clean.to_ascii_lowercase();
            if is_tiny_img(&attrs) || is_tracker_url(&src_norm) { stripped_trackers += 1; continue; }
            let alt = attrs.iter().find(|(k, _)| k == "alt").map_or("", |(_, v)| v.as_str());
            let resolved_src = if src_norm.starts_with("cid:") {
                let clean_cid = raw_clean[4..].trim_matches(['<', '>']);
                if clean_cid.is_empty() { continue; }
                format!("/api/v3/inbox/messages/{message_id}/cid/{}", url_encode_component(clean_cid))
            } else if matches!(
                src_norm.split_once(';').map(|(p, _)| p),
                Some("data:image/png" | "data:image/jpeg" | "data:image/gif" | "data:image/webp" | "data:image/avif")
            ) {
                raw_src.to_owned()
            } else if src_norm.starts_with("https://") || src_norm.starts_with("http://") {
                has_remote_images = true;
                remote_image_count += 1;
                proxy_url_builder.map_or_else(String::new, |builder| builder(raw_src))
            } else { continue; };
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
                    let clean: String = v.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '%' | '-' | ' ')).take(32).collect();
                    if !clean.is_empty() { out.push(' '); out.push_str(&k); out.push_str("=\""); out.push_str(&clean); out.push('"'); }
                }
                _ => {}
            }
        }
        out.push('>');
    }
    SanitizedEmailHtml { html: out, has_remote_images, remote_image_count, stripped_trackers }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_xss_and_trackers_and_rewrites_cid_and_proxy() {
        let raw = r#"<html><head><script>alert(1)</script></head><body>
            <p onclick="evil()" style="color:#222; position:  fixed; background:\75rl(https://t.example/x)">Hello <a href="javascript:alert(1)">bad</a>
            <a href="https://example.org/menu?a=1&amp;b=2">Menu</a></p>
            <img src="cid:logo@venue.de" alt="Logo"><img src="https://cdn.example.org/dish.jpg?w=600&amp;sig=ok" style="border-width:1px" alt="Dish">
            <img src="https://track.example.org/open.gif" width="1" height="1"><iframe src="https://evil.example"></iframe></body></html>"#;
        let blocked = sanitize_email_html(raw, 42, None);
        assert!(!blocked.html.contains("script") && !blocked.html.contains("onclick") && !blocked.html.contains("javascript:") && !blocked.html.contains("iframe") && !blocked.html.contains("position") && !blocked.html.contains("t.example"));
        assert!(blocked.html.contains("href=\"https://example.org/menu?a=1&amp;b=2\"") && !blocked.html.contains("&amp;amp;") && blocked.html.contains("/api/v3/inbox/messages/42/cid/logo%40venue.de"));
        assert!(blocked.has_remote_images && blocked.remote_image_count == 1 && blocked.stripped_trackers == 1);
        let proxied = sanitize_email_html(raw, 42, Some(&|u| { assert!(!u.contains("&amp;")); format!("/api/v3/inbox/image-proxy?url={}", url_encode_component(u)) }));
        assert!(proxied.html.contains("dish.jpg%3Fw%3D600%26sig%3Dok") && proxied.stripped_trackers == 1);
        assert_eq!(sanitize_email_html("<!--><p>Invoice #123</p>", 1, None).html, "<p>Invoice #123</p>");
        assert_eq!(sanitize_email_html("<p>Price < 50 EUR</p><p>Next</p>", 1, None).html, "<p>Price &lt; 50 EUR</p><p>Next</p>");
        assert_eq!(sanitize_email_html("<script>var a='<b x=\"';</script><p title=\"ok\">Body</p>", 1, None).html, "<p>Body</p>");
    }

    #[test]
    fn normalizes_german_and_english_reply_subjects() {
        assert_eq!(normalize_email_subject("Re: Aw: Privatfeier 40 Personen"), "Privatfeier 40 Personen");
        assert_eq!(normalize_email_subject("WG: Fwd: Angebot Hochzeit"), "Angebot Hochzeit");
        assert_eq!(compute_email_thread_key(7, "Re: Privatfeier 40p", ""), compute_email_thread_key(7, "Aw: Privatfeier 40p", ""));
    }
}
