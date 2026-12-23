//! Pure-Rust SWIFT `MT940` German Bank Statement Parser (`:61:` + structured/unstructured `:86:`).

use statera_core::MinorUnits;

use crate::german::Camt053Entry;

fn parse_mt940_amount(s: &str) -> Option<MinorUnits> {
    crate::german::sepa_camt::parse_decimal_minor(s)
}

fn clean_mt940_86(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.contains('?') {
        return trimmed.to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    for seg in trimmed.split('?').skip(1) {
        if let (Some(tag), Some(val_raw)) = (seg.get(..2), seg.get(2..))
            && tag.bytes().all(|b| b.is_ascii_digit())
        {
            let val = val_raw.trim();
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
/// Statera's Lean-proved idempotent bank statement importer (UTF-8 safe, fail-closed on non-MT940 input).
pub fn parse_mt940_entries(mt940: &str) -> Result<Vec<Camt053Entry>, String> {
    let mut entries: Vec<Camt053Entry> = Vec::new();
    let mut current: Option<Camt053Entry> = None;
    let mut in_86 = false;
    let mut raw_86 = String::new();
    let mut saw_mt940_tag = false;

    let mut seen_fp_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut flush = |cur: &mut Option<Camt053Entry>,
                     buf86: &mut String,
                     out: &mut Vec<Camt053Entry>| {
        if let Some(mut e) = cur.take() {
            if !buf86.is_empty() {
                e.remittance_info = clean_mt940_86(buf86);
            }
            let raw_ref = e.bank_tx_id.trim();
            let upper = raw_ref.to_ascii_uppercase();
            let is_placeholder = raw_ref.is_empty()
                || upper == "NONREF"
                || upper == "NOTPROVIDED"
                || upper.ends_with("NONREF")
                || upper.starts_with("NTRF") && upper.len() <= 10;
            if is_placeholder {
                let fp_key = format!(
                    "{}|{}|{}|{}",
                    e.booking_date,
                    if e.is_credit { "C" } else { "D" },
                    e.amount_minor,
                    e.remittance_info.trim()
                );
                let occ = seen_fp_counts.entry(fp_key.clone()).or_insert(0);
                *occ += 1;
                let digest = statera_pqc::sha3_256_hex(format!("{fp_key}|#{occ}").as_bytes());
                e.bank_tx_id = format!("mt940-fp-{}", &digest[..24]);
            }
            if e.amount_minor > 0 {
                out.push(e);
            }
        }
        buf86.clear();
    };

    let mut saw_eur_balance_currency = false;
    for raw_line in mt940.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.starts_with(":20:") || line.starts_with(":60F:") || line.starts_with(":60M:") || line.starts_with(":62F:") || line.starts_with(":62M:") || line.starts_with(":61:") {
            saw_mt940_tag = true;
        }
        if let Some(bal) = line
            .strip_prefix(":60F:")
            .or_else(|| line.strip_prefix(":60M:"))
            .or_else(|| line.strip_prefix(":62F:"))
            .or_else(|| line.strip_prefix(":62M:"))
        {
            let Some(ccy) = bal.get(7..10) else {
                return Err(format!("malformed MT940 balance line missing ISO currency: {line}"));
            };
            if !ccy.eq_ignore_ascii_case("EUR") {
                return Err(format!("non-EUR MT940 currency '{ccy}' rejected (EUR ledger requires explicit FX conversion)"));
            }
            saw_eur_balance_currency = true;
        }
        if let Some(rest) = line.strip_prefix(":61:") {
            flush(&mut current, &mut raw_86, &mut entries);
            in_86 = false;
            let (Some(yy), Some(mm), Some(dd)) = (rest.get(0..2), rest.get(2..4), rest.get(4..6)) else {
                return Err("malformed MT940 :61: line (date prefix too short)".to_owned());
            };
            if !yy.bytes().all(|b| b.is_ascii_digit()) || !mm.bytes().all(|b| b.is_ascii_digit()) || !dd.bytes().all(|b| b.is_ascii_digit()) {
                return Err("malformed MT940 :61: value date (expected YYMMDD digits)".to_owned());
            }
            // SWIFT MT940 :61: carries 6-digit Value Date (Valuta) followed by optional 4-digit Entry Date (Buchungstag, MMDD).
            // Use Entry Date as GoBD booking_date with year-boundary rollover (Dec/Jan) when present.
            let (booking_date, pos) = if let Some(ed) = rest.get(6..10)
                && ed.bytes().all(|b| b.is_ascii_digit())
            {
                let vy: i32 = 2000 + yy.parse::<i32>().unwrap_or(26);
                let vm: u32 = mm.parse::<u32>().unwrap_or(1);
                let em: u32 = ed[0..2].parse::<u32>().unwrap_or(vm);
                let ey = if vm == 1 && em == 12 { vy - 1 } else if vm == 12 && em == 1 { vy + 1 } else { vy };
                (format!("{ey:04}-{}-{}", &ed[0..2], &ed[2..4]), 10)
            } else {
                (format!("20{yy}-{mm}-{dd}"), 6)
            };
            let Some(tail) = rest.get(pos..) else {
                return Err("malformed MT940 :61: truncated after date".to_owned());
            };
            let (is_credit, after_dc) = if let Some(s) = tail.strip_prefix("RC") {
                (false, s)
            } else if let Some(s) = tail.strip_prefix("RD") {
                (true, s)
            } else if let Some(s) = tail.strip_prefix('C') {
                (true, s)
            } else if let Some(s) = tail.strip_prefix('D') {
                (false, s)
            } else {
                return Err("malformed MT940 :61: missing C/D/RC/RD debit/credit indicator".to_owned());
            };
            // Optional single funds-code letter before amount digits
            let amt_start = after_dc
                .bytes()
                .position(|b| b.is_ascii_digit())
                .ok_or_else(|| "malformed MT940 :61: missing amount digits".to_owned())?;
            let after_funds = &after_dc[amt_start..];
            let amt_end = after_funds
                .bytes()
                .position(|b| !b.is_ascii_digit() && b != b',' && b != b'.')
                .unwrap_or(after_funds.len());
            let amt_str = &after_funds[..amt_end];
            let amount_minor = parse_mt940_amount(amt_str)
                .ok_or_else(|| format!("malformed MT940 :61: amount '{amt_str}'"))?;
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
        } else if line.starts_with(':') || line == "-" {
            if in_86 {
                in_86 = false;
            }
            if line.starts_with(":62") || line == "-" {
                flush(&mut current, &mut raw_86, &mut entries);
            }
        } else if in_86 {
            raw_86.push_str(line);
        }
    }
    flush(&mut current, &mut raw_86, &mut entries);
    if !mt940.trim().is_empty() && !saw_mt940_tag {
        return Err("input is not a valid SWIFT MT940 statement (missing :20:/:61:/:60F:/:62F: tags)".to_owned());
    }
    if !entries.is_empty() && !saw_eur_balance_currency {
        return Err("MT940 statement missing EUR balance header (:60F:/:60M:/:62F:/:62M:) — refusing unverified currency".to_owned());
    }
    Ok(entries)
}
