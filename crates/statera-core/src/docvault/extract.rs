//! Pure-Rust document field extractors (dates, amounts, references, XML blocks).

use crate::MinorUnits;

use super::sanitize_slug;

pub(super) fn sanitize_extension(original_filename: &str) -> String {
    let ext = original_filename
        .rsplit_once('.')
        .map_or("txt", |(_, e)| e)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    if ext.is_empty() {
        "txt".to_owned()
    } else {
        ext
    }
}

fn valid_ymd(y: u32, m: u32, d: u32) -> bool {
    (2000..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// Extract the first plausible document date in `YYYY-MM-DD` (handles ISO `YYYY-MM-DD`
/// and German `DD.MM.YYYY`).
pub fn extract_document_date(text: &str, fallback_date: &str) -> String {
    let bytes = text.as_bytes();
    if bytes.len() >= 10 {
        for i in 0..=bytes.len() - 10 {
            let s = &bytes[i..i + 10];
            if s[4] == b'-'
                && s[7] == b'-'
                && s[0..4].iter().all(u8::is_ascii_digit)
                && s[5..7].iter().all(u8::is_ascii_digit)
                && s[8..10].iter().all(u8::is_ascii_digit)
                && let Ok(seg) = std::str::from_utf8(s)
            {
                let y: u32 = seg[0..4].parse().unwrap_or(0);
                let m: u32 = seg[5..7].parse().unwrap_or(0);
                let d: u32 = seg[8..10].parse().unwrap_or(0);
                if valid_ymd(y, m, d) {
                    return seg.to_owned();
                }
            }
        }
        for i in 0..=bytes.len() - 10 {
            let s = &bytes[i..i + 10];
            if s[2] == b'.'
                && s[5] == b'.'
                && s[0..2].iter().all(u8::is_ascii_digit)
                && s[3..5].iter().all(u8::is_ascii_digit)
                && s[6..10].iter().all(u8::is_ascii_digit)
                && let Ok(seg) = std::str::from_utf8(s)
            {
                let d: u32 = seg[0..2].parse().unwrap_or(0);
                let m: u32 = seg[3..5].parse().unwrap_or(0);
                let y: u32 = seg[6..10].parse().unwrap_or(0);
                if valid_ymd(y, m, d) {
                    return format!("{y:04}-{m:02}-{d:02}");
                }
            }
        }
    }
    fallback_date.to_owned()
}

fn parse_amount_token(token: &str) -> Option<MinorUnits> {
    let cleaned = token
        .trim()
        .trim_matches(|c: char| !c.is_ascii_digit() && c != ',' && c != '.');
    if cleaned.len() < 4 {
        return None;
    }
    if let Some((whole_part, frac_part)) = cleaned.rsplit_once(',')
        && frac_part.len() == 2
        && frac_part.chars().all(|c| c.is_ascii_digit())
    {
        let digits: String = whole_part
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() && whole_part.chars().all(|c| c.is_ascii_digit() || c == '.') {
            let w: u64 = digits.parse().ok()?;
            let f: u64 = frac_part.parse().ok()?;
            return w.checked_mul(100)?.checked_add(f);
        }
    }
    if let Some((whole_part, frac_part)) = cleaned.rsplit_once('.')
        && frac_part.len() == 2
        && frac_part.chars().all(|c| c.is_ascii_digit())
        && !whole_part.is_empty()
        && whole_part.chars().all(|c| c.is_ascii_digit() || c == ',')
    {
        let digits: String = whole_part
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let w: u64 = digits.parse().ok()?;
        let f: u64 = frac_part.parse().ok()?;
        return w.checked_mul(100)?.checked_add(f);
    }
    None
}

/// Extract the primary/gross EUR amount in minor units from document text or XML tags.
pub fn extract_gross_amount_minor(text: &str) -> MinorUnits {
    for tag in ["PayableAmount", "TaxInclusiveAmount", "Amt"] {
        let open = format!("<{tag}");
        let open_cbc = format!("<cbc:{tag}");
        for marker in [open.as_str(), open_cbc.as_str()] {
            if let Some(pos) = text.find(marker) {
                let tail = &text[pos..];
                if let Some(gt) = tail.find('>') {
                    let after = &tail[gt + 1..];
                    if let Some(lt) = after.find('<')
                        && let Some(minor) = parse_amount_token(&after[..lt])
                    {
                        return minor;
                    }
                }
            }
        }
    }

    let mut preferred: Vec<MinorUnits> = Vec::new();
    let mut fallback_max: MinorUnits = 0;
    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        let is_total_line = low.contains("gesamt")
            || low.contains("brutto")
            || low.contains("endbetrag")
            || low.contains("zahlbetrag")
            || low.contains("summe")
            || low.contains("total")
            || low.contains("miete")
            || low.contains("betrag")
            || low.contains("auszahlung")
            || low.contains("zahllast");
        for tok in
            line.split(|c: char| c.is_whitespace() || matches!(c, '€' | ';' | ':' | '(' | ')'))
        {
            if let Some(minor) = parse_amount_token(tok)
                && minor > 0
                && minor < 10_000_000_000
            {
                if is_total_line {
                    preferred.push(minor);
                }
                if minor > fallback_max {
                    fallback_max = minor;
                }
            }
        }
    }
    preferred.into_iter().max().unwrap_or(fallback_max)
}

/// Extract an invoice/document reference code (e.g. `RE-2026-0042`, `INV-2026-101`, `Z-BON-0412`).
pub fn extract_doc_ref(text: &str) -> String {
    for tag in ["cbc:ID", "AcctSvcrRef", "EndToEndId", "MsgId"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(s) = text.find(&open) {
            let after = &text[s + open.len()..];
            if let Some(e) = after.find(&close) {
                let candidate = sanitize_slug(&after[..e], 24);
                if candidate.len() >= 3 {
                    return candidate;
                }
            }
        }
    }
    let prefixes = [
        "RE-", "RG-", "INV-", "SO-", "EV-", "Z-", "TSE-", "BELEG-", "UST-", "MV-", "LOHN-",
    ];
    for tok in
        text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '(' | ')' | '"'))
    {
        let up = tok.to_ascii_uppercase();
        if prefixes.iter().any(|p| up.starts_with(p)) && tok.len() >= 5 {
            return sanitize_slug(tok, 24);
        }
    }
    String::new()
}

pub(super) fn extract_xml_tag_in_block(
    text: &str,
    block_tag: &str,
    inner_tag: &str,
) -> Option<String> {
    let open_b = format!("<{block_tag}>");
    let close_b = format!("</{block_tag}>");
    let bs = text.find(&open_b)?;
    let rest = &text[bs + open_b.len()..];
    let be = rest.find(&close_b)?;
    let blk = &rest[..be];
    let open_i = format!("<{inner_tag}>");
    let close_i = format!("</{inner_tag}>");
    let is = blk.find(&open_i)?;
    let irest = &blk[is + open_i.len()..];
    let ie = irest.find(&close_i)?;
    Some(irest[..ie].trim().to_owned())
}
