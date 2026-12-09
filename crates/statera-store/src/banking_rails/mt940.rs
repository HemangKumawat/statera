//! Pure-Rust SWIFT `MT940` German Bank Statement Parser (`:61:` + structured/unstructured `:86:`).

use statera_core::MinorUnits;

use crate::german::Camt053Entry;

fn parse_mt940_amount(s: &str) -> Option<MinorUnits> {
    let cleaned = s.trim().replace(',', ".");
    if let Some((w, f)) = cleaned.split_once('.') {
        let whole: u64 = w.parse().ok()?;
        let frac_str = match f.len() {
            0 => "00".to_owned(),
            1 => format!("{f}0"),
            _ => f[..2].to_owned(),
        };
        let frac: u64 = frac_str.parse().ok()?;
        whole.checked_mul(100)?.checked_add(frac)
    } else {
        let whole: u64 = cleaned.parse().ok()?;
        whole.checked_mul(100)
    }
}

fn clean_mt940_86(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.contains('?') {
        return trimmed.to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    for seg in trimmed.split('?').skip(1) {
        if seg.len() >= 2 {
            let tag = &seg[..2];
            let val = seg[2..].trim();
            if !val.is_empty()
                && (tag == "00"
                    || ("20"..="29").contains(&tag)
                    || tag == "32"
                    || tag == "33"
                    || ("60"..="63").contains(&tag))
            {
                parts.push(val.to_owned());
            }
        }
    }
    if parts.is_empty() {
        trimmed.to_owned()
    } else {
        parts.join(" ")
    }
}

/// Parse a SWIFT `MT940` statement into normalized [`Camt053Entry`] records ready for
/// Statera's Lean-proved idempotent bank statement importer.
pub fn parse_mt940_entries(mt940: &str) -> Vec<Camt053Entry> {
    let mut entries: Vec<Camt053Entry> = Vec::new();
    let mut current: Option<Camt053Entry> = None;
    let mut in_86 = false;
    let mut raw_86 = String::new();

    let flush = |cur: &mut Option<Camt053Entry>,
                 buf86: &mut String,
                 out: &mut Vec<Camt053Entry>| {
        if let Some(mut e) = cur.take() {
            if !buf86.is_empty() {
                e.remittance_info = clean_mt940_86(buf86);
            }
            if e.amount_minor > 0 {
                out.push(e);
            }
        }
        buf86.clear();
    };

    for raw_line in mt940.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(":61:") {
            flush(&mut current, &mut raw_86, &mut entries);
            in_86 = false;
            if rest.len() < 10 {
                continue;
            }
            let yy = &rest[0..2];
            let mm = &rest[2..4];
            let dd = &rest[4..6];
            let booking_date = format!("20{yy}-{mm}-{dd}");

            // Skip optional 4-digit entry date (MMDD)
            let mut pos = 6usize;
            if rest.len() >= 10 && rest[6..10].chars().all(|c| c.is_ascii_digit()) {
                pos = 10;
            }
            let tail = &rest[pos..];
            let (is_credit, after_dc) = if let Some(s) = tail.strip_prefix("RC") {
                (false, s)
            } else if let Some(s) = tail.strip_prefix("RD") {
                (true, s)
            } else if let Some(s) = tail.strip_prefix('C') {
                (true, s)
            } else if let Some(s) = tail.strip_prefix('D') {
                (false, s)
            } else {
                continue;
            };
            // Optional single funds-code letter before amount digits
            let amt_start = after_dc
                .bytes()
                .position(|b| b.is_ascii_digit())
                .unwrap_or(0);
            let after_funds = &after_dc[amt_start..];
            let amt_end = after_funds
                .bytes()
                .position(|b| !b.is_ascii_digit() && b != b',' && b != b'.')
                .unwrap_or(after_funds.len());
            let amt_str = &after_funds[..amt_end];
            let Some(amount_minor) = parse_mt940_amount(amt_str) else {
                continue;
            };
            let ref_tail = &after_funds[amt_end..];
            let bank_tx_id = ref_tail
                .split_once("//")
                .map(|(_, bank_ref)| bank_ref.trim())
                .filter(|s| !s.is_empty())
                .map_or_else(
                    || {
                        let cleaned = ref_tail.trim();
                        if cleaned.is_empty() {
                            format!("mt940-{}-{}", booking_date, entries.len() + 1)
                        } else {
                            cleaned.to_owned()
                        }
                    },
                    ToOwned::to_owned,
                );
            current = Some(Camt053Entry {
                bank_tx_id,
                amount_minor,
                is_credit,
                booking_date,
                remittance_info: String::new(),
            });
        } else if let Some(rest) = line.strip_prefix(":86:") {
            in_86 = true;
            raw_86.clear();
            raw_86.push_str(rest);
        } else if line.starts_with(':') || line.starts_with('-') {
            if in_86 {
                in_86 = false;
            }
            if line.starts_with(":62") || line.starts_with('-') {
                flush(&mut current, &mut raw_86, &mut entries);
            }
        } else if in_86 {
            raw_86.push_str(line);
        }
    }
    flush(&mut current, &mut raw_86, &mut entries);
    entries
}
