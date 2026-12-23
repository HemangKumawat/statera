//! Strict HTML5 state-machine tag/attribute/URI allowlist verifier for Venue CMS HTML fragments.
//!
//! Replaces ad-hoc substring scanning so parser-differential XSS payloads (quoted `>` inside
//! attributes, missing whitespace after quotes, named HTML5 entities like `&colon;`/`&tab;`,
//! `data:image/svg+xml`, active tags, `on*` handlers, and `data-alt` spoofing) are all blocked
//! fail-closed.

#[derive(Debug, Default, Clone, Copy)]
pub struct HtmlAuditSummary {
    pub has_main: bool,
    pub has_h1: bool,
    pub has_lang: bool,
}

const ALLOWED_TAGS: &[&str] = &[
    "main", "header", "footer", "nav", "section", "article", "aside", "div", "span", "p",
    "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "dl", "dt", "dd",
    "table", "thead", "tbody", "tfoot", "tr", "th", "td", "caption", "colgroup", "col",
    "a", "img", "strong", "em", "b", "i", "u", "small", "br", "hr", "figure", "figcaption",
    "blockquote", "time", "address", "details", "summary", "abbr", "code", "pre", "sup", "sub",
    "cite", "mark", "html", "body",
];

const ALLOWED_ATTRS: &[&str] = &[
    "id", "class", "lang", "dir", "title", "role", "href", "src", "alt", "width", "height",
    "loading", "decoding", "target", "rel", "datetime", "scope", "colspan", "rowspan", "open",
    "tabindex", "cite", "type",
];

fn is_allowed_attr(name: &str) -> bool {
    if ALLOWED_ATTRS.contains(&name) {
        return true;
    }
    if let Some(rest) = name.strip_prefix("aria-") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    }
    if let Some(rest) = name.strip_prefix("data-") {
        return !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    }
    false
}

/// Decode numeric (`&#...;`, `&#x...;`) and dangerous named HTML5 entities before URI validation.
pub(super) fn decode_html_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if i + 2 < b.len() && b[i + 1] == b'#' {
                let (hex, dstart) = if matches!(b[i + 2], b'x' | b'X') { (true, i + 3) } else { (false, i + 2) };
                let mut end = dstart;
                while end < b.len() && ((hex && b[end].is_ascii_hexdigit()) || (!hex && b[end].is_ascii_digit())) {
                    end += 1;
                }
                if end > dstart {
                    if let Ok(v) = u32::from_str_radix(&raw[dstart..end], if hex { 16 } else { 10 })
                        && let Some(ch) = char::from_u32(v)
                    {
                        out.push(ch);
                    }
                    i = if end < b.len() && b[end] == b';' { end + 1 } else { end };
                    continue;
                }
            } else {
                let mut end = i + 1;
                while end < b.len() && b[end].is_ascii_alphabetic() && end - i <= 24 {
                    end += 1;
                }
                let has_semi = end < b.len() && b[end] == b';';
                let name = raw[i + 1..end].to_ascii_lowercase();
                let decoded = match name.as_str() {
                    "colon" => Some(':'),
                    "period" => Some('.'),
                    "tab" => Some('\t'),
                    "newline" => Some('\n'),
                    "sol" => Some('/'),
                    "bsol" => Some('\\'),
                    "amp" if has_semi => Some('&'),
                    "lt" if has_semi => Some('<'),
                    "gt" if has_semi => Some('>'),
                    "quot" if has_semi => Some('"'),
                    "apos" if has_semi => Some('\''),
                    "nbsp" if has_semi => Some(' '),
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i = if has_semi { end + 1 } else { end };
                    continue;
                }
            }
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_percent_and_idna(s: &str) -> String {
    let b = s.as_bytes();
    let mut pct_bytes = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len()
            && let Some(hi) = char::from(b[i + 1]).to_digit(16)
            && let Some(lo) = char::from(b[i + 2]).to_digit(16)
            && let Ok(val) = u8::try_from((hi << 4) | lo)
        {
            pct_bytes.push(val);
            i += 3;
            continue;
        }
        pct_bytes.push(b[i]);
        i += 1;
    }
    let decoded = String::from_utf8_lossy(&pct_bytes);
    decoded
        .chars()
        .filter(|c| !c.is_control() && !c.is_ascii_whitespace() && !matches!(c, '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{034F}' | '\u{FEFF}'))
        .map(|c| match c {
            '\u{3002}' | '\u{FF0E}' | '\u{FF61}' => '.',
            '\u{017F}' => 's',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect::<String>()
        .to_ascii_lowercase()
}

fn is_forbidden_google_fonts_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "fonts.googleapis.com"
        || h.ends_with(".fonts.googleapis.com")
        || h == "fonts.gstatic.com"
        || h.ends_with(".fonts.gstatic.com")
}

fn canonical_http_url_host(candidate: &str) -> Option<String> {
    let trimmed = candidate.trim();
    let with_scheme = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_owned()
    };
    let parsed = url::Url::parse(&with_scheme).ok()?;
    parsed.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase())
}

pub(super) fn contains_forbidden_google_fonts(raw: &str) -> bool {
    let decoded = decode_html_entities(raw);
    let norm = decode_percent_and_idna(&decoded);
    if norm.contains("fonts.googleapis.com") || norm.contains("fonts.gstatic.com") {
        return true;
    }
    // Strip embedded tabs/CR/LF/control chars (WHATWG URL preprocessing) before splitting URL delimiters so `font&#x09;s.googleap&#x2170;s.com` cannot evade IDNA canonicalization.
    let stripped: String = decoded.chars().filter(|&c| !c.is_control() && !matches!(c, '\t' | '\n' | '\r')).collect();
    for token in stripped.split([' ', '"', '\'', '(', ')', '<', '>', ';', ',']) {
        let low = token.to_ascii_lowercase();
        let start = low.find("https://").or_else(|| low.find("http://")).or_else(|| low.find("//"));
        if let Some(idx) = start
            && let Some(h) = canonical_http_url_host(&token[idx..])
            && is_forbidden_google_fonts_host(&h)
        {
            return true;
        }
    }
    false
}

fn is_safe_cms_uri(raw: &str) -> bool {
    let decoded = decode_html_entities(raw);
    let trimmed = decoded.trim();
    if trimmed.is_empty() { return true; }
    if trimmed.contains('\\') { return false; }
    let normalized: String = trimmed.chars().filter(|c| !c.is_control() && !c.is_ascii_whitespace()).collect();
    let low = normalized.to_ascii_lowercase();
    if contains_forbidden_google_fonts(raw) { return false; }
    if low.starts_with("//") { return false; }
    if low.starts_with("https://") || low.starts_with("http://") {
        let after = &normalized[if low.starts_with("https://") { 8 } else { 7 }..];
        let authority = after.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('&') { return false; }
        // Parse with WHATWG url::Url (full UTS #46 IDNA canonicalization) — fail closed on parse errors.
        let Ok(parsed) = url::Url::parse(&normalized) else {
            return false;
        };
        let Some(host) = parsed.host_str() else {
            return false;
        };
        if is_forbidden_google_fonts_host(host) {
            return false;
        }
        return true;
    }
    if low.starts_with("mailto:") || low.starts_with("tel:") || low.starts_with('/') || low.starts_with('#') {
        return true;
    }
    let prefix = low.split(['/', '?', '#']).next().unwrap_or("");
    !prefix.contains(':') && !prefix.contains('&')
}

/// Strictly verify an HTML fragment using a real HTML5 tag/attribute/URI allowlist tokenizer.
pub fn audit_cms_html(raw: &str, label: &str, check_img_alt: bool, errors: &mut Vec<String>) -> HtmlAuditSummary {
    let mut sum = HtmlAuditSummary::default();
    let b = raw.as_bytes();
    let mut i = 0;
    let mut reported_img_alt = false;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if raw[i..].starts_with("<!--") {
            errors.push(format!("XSS: HTML comments are forbidden in {label}"));
            return sum;
        }
        if i + 1 >= b.len() {
            break;
        }
        if matches!(b[i + 1], b'!' | b'?') {
            errors.push(format!("XSS: forbidden markup declaration or processing instruction in {label}"));
            return sum;
        }
        let is_close = b[i + 1] == b'/';
        let name_start = if is_close { i + 2 } else { i + 1 };
        if is_close && (name_start >= b.len() || !b[name_start].is_ascii_alphabetic()) {
            errors.push(format!("XSS: malformed closing tag or bogus comment in {label}"));
            return sum;
        }
        if name_start >= b.len() || !b[name_start].is_ascii_alphabetic() {
            // Bare '<' not starting a tag (e.g. text "1 < 2")
            i += 1;
            continue;
        }
        let mut p = name_start;
        while p < b.len() && b[p].is_ascii_alphanumeric() {
            p += 1;
        }
        let tag = raw[name_start..p].to_ascii_lowercase();
        if !ALLOWED_TAGS.contains(&tag.as_str()) {
            errors.push(format!("XSS: forbidden HTML element '<{tag}>' in {label}"));
        } else if !is_close {
            if tag == "main" { sum.has_main = true; }
            if tag == "h1" { sum.has_h1 = true; }
        }
        // Parse attributes with HTML5 quote awareness (`>` inside quotes does NOT terminate the tag!)
        let mut img_has_alt = false;
        let mut closed = false;
        while p < b.len() {
            while p < b.len() && (b[p].is_ascii_whitespace() || b[p] == b'/') {
                p += 1;
            }
            if p >= b.len() {
                break;
            }
            if b[p] == b'>' {
                p += 1;
                closed = true;
                break;
            }
            let a_start = p;
            while p < b.len()
                && !b[p].is_ascii_whitespace()
                && !matches!(b[p], b'=' | b'/' | b'>' | b'"' | b'\'' | b'<')
            {
                p += 1;
            }
            if p == a_start {
                errors.push(format!("XSS: malformed attribute syntax in <{tag}> in {label}"));
                p += 1;
                continue;
            }
            let attr = raw[a_start..p].to_ascii_lowercase();
            while p < b.len() && b[p].is_ascii_whitespace() {
                p += 1;
            }
            let mut val: Option<&str> = None;
            if p < b.len() && b[p] == b'=' {
                p += 1;
                while p < b.len() && b[p].is_ascii_whitespace() {
                    p += 1;
                }
                if p < b.len() && matches!(b[p], b'"' | b'\'') {
                    let q = b[p];
                    p += 1;
                    let v_start = p;
                    while p < b.len() && b[p] != q {
                        if matches!(b[p], b'<' | b'>') {
                            errors.push(format!("XSS: raw '<' or '>' forbidden inside quoted attribute '{attr}' on <{tag}> in {label}"));
                        }
                        p += 1;
                    }
                    if p >= b.len() {
                        errors.push(format!("XSS: unclosed quoted attribute '{attr}' on <{tag}> in {label}"));
                        return sum;
                    }
                    val = Some(&raw[v_start..p]);
                    p += 1;
                } else {
                    let v_start = p;
                    while p < b.len() && !b[p].is_ascii_whitespace() && b[p] != b'>' {
                        if matches!(b[p], b'"' | b'\'' | b'<' | b'`') {
                            errors.push(format!("XSS: unsafe character in unquoted attribute '{attr}' on <{tag}> in {label}"));
                        }
                        p += 1;
                    }
                    val = Some(&raw[v_start..p]);
                }
            }
            if is_close {
                errors.push(format!("XSS: unexpected attribute '{attr}' on closing </{tag}> in {label}"));
                continue;
            }
            if !is_allowed_attr(&attr) {
                errors.push(format!("XSS: forbidden HTML attribute '{attr}' on <{tag}> in {label}"));
                continue;
            }
            if attr == "lang" {
                sum.has_lang = true;
            }
            if tag == "img" && attr == "alt" {
                img_has_alt = true;
            }
            if matches!(attr.as_str(), "href" | "src" | "cite")
                && let Some(u) = val
                && !is_safe_cms_uri(u)
            {
                errors.push(format!("XSS: forbidden URI in {attr} on <{tag}> in {label}"));
            }
        }
        if !closed {
            errors.push(format!("XSS: unclosed HTML tag '<{tag}' in {label}"));
            return sum;
        }
        if check_img_alt && !is_close && tag == "img" && !img_has_alt && !reported_img_alt {
            errors.push("L8: BFSG WCAG 2.1 AA — <img> element missing alt attribute".to_owned());
            reported_img_alt = true;
        }
        i = p;
    }
    sum
}
