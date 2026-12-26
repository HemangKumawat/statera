//! `DATEV EXTF v700 v13` 38-column DUO exporter (Col-20 `Beleglink` + Cols 37–38 `KOST1`/`KOST2`)
//! and configurable German `Mehrzweckgutschein` GL liability account (`1718` / `1796` / `3272`).

use std::collections::HashMap;
use std::fmt::Write as _;

use rusqlite::params;
use statera_core::ledger::{JournalMove, MoveState};
use statera_core::{AccountId, CompanyId};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::datev_gobd_elster::csv_cell;

/// Per-journal-move DATEV Unternehmen Online (`DUO`) & cost-center metadata.
#[derive(Debug, Clone, Default)]
pub struct DatevDuoMeta {
    /// Col 20 (`Beleglink`): strict RFC-4122 UUID formatted as `BEDI "<uuid>"`.
    pub beleglink: String,
    /// Col 21 (`Beleginfo - Art 1`): e.g. `Statera-Archiv`.
    pub beleginfo_art_1: String,
    /// Col 22 (`Beleginfo - Inhalt 1`): local `GoBD` vault canonical relative path.
    pub beleginfo_inhalt_1: String,
    /// Col 37 (`KOST1 - Kostenstelle`): venue/branch cost center (max 8 chars per DATEV spec).
    pub kost1: String,
    /// Col 38 (`KOST2 - Kostenstelle`): optional secondary cost unit (max 8 chars).
    pub kost2: String,
}

fn duo_uuid_from_seed(seed_hex: &str, fallback_id: i64) -> String {
    let mut h: String = seed_hex.chars().filter(char::is_ascii_hexdigit).take(32).collect();
    if h.len() < 32 {
        let tag = format!("{fallback_id:032x}");
        h.push_str(&tag[..32 - h.len()]);
    }
    let b = h.to_ascii_lowercase();
    // Set RFC-4122 v4/variant nibbles deterministically for DATEV DUO Beleglink GUID validation.
    let v_char = match b.as_bytes()[16] {
        b'0' | b'4' | b'8' | b'c' => '8',
        b'1' | b'5' | b'9' | b'd' => '9',
        b'2' | b'6' | b'a' | b'e' => 'a',
        _ => 'b',
    };
    format!("{}-{}-4{}-{v_char}{}-{}", &b[0..8], &b[8..12], &b[13..16], &b[17..20], &b[20..32])
}

const DATEV_EXTF_38_COL_HEADER: &str = "\
Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;Kurs;Basis-Umsatz;WKZ Basis-Umsatz;\
Konto;Gegenkonto (ohne BU-Schluessel);BU-Schluessel;Belegdatum;Belegfeld 1;Belegfeld 2;Skonto;Buchungstext;\
Postensperre;Diverse Adressnummer;Geschaeftspartnerbank;Sachverhalt;Zinssperre;Beleglink;\
Beleginfo - Art 1;Beleginfo - Inhalt 1;Beleginfo - Art 2;Beleginfo - Inhalt 2;\
Beleginfo - Art 3;Beleginfo - Inhalt 3;Beleginfo - Art 4;Beleginfo - Inhalt 4;\
Beleginfo - Art 5;Beleginfo - Inhalt 5;Beleginfo - Art 6;Beleginfo - Inhalt 6;\
Beleginfo - Art 7;Beleginfo - Inhalt 7;Beleginfo - Art 8;Beleginfo - Inhalt 8;\
KOST1 - Kostenstelle;KOST2 - Kostenstelle\n";

fn datev_text_cell(s: &str, max_chars: usize) -> String {
    csv_cell(s).replace('"', "'").chars().take(max_chars).collect()
}

fn datev_kost_cell(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(8)
        .collect::<String>()
        .to_ascii_uppercase()
}

/// Render a strict 38-column `DATEV EXTF v700 v13` Buchungsstapel CSV with Col-20 `Beleglink`
/// and Cols 37–38 `KOST1`/`KOST2` cost centers.
#[expect(clippy::too_many_arguments, reason = "DATEV EXTF v700 header + DUO metadata parameters")]
pub fn render_datev_extf_csv_with_duo<S1: std::hash::BuildHasher, S2: std::hash::BuildHasher>(
    company_name: &str,
    beraternummer: &str,
    mandantennummer: &str,
    moves: &[JournalMove],
    skr_code: &str,
    booking_dates: &HashMap<u64, String, S1>,
    duo_meta: &HashMap<u64, DatevDuoMeta, S2>,
    explicit_year: Option<u32>,
) -> String {
    let berlin = crate::slice9::berlin_now();
    let now_ts = berlin.format("%Y%m%d%H%M%S000");
    let year = berlin.format("%Y");
    let clean_name = datev_text_cell(company_name, 30);
    let skr = match skr_code.trim() { "04" => "04", "42" => "42", _ => "03" };
    let mut out = String::new();
    let clean_berater = if !beraternummer.is_empty() && beraternummer.chars().all(|c| c.is_ascii_digit()) { beraternummer } else { "10001" };
    let clean_mandant = if !mandantennummer.is_empty() && mandantennummer.chars().all(|c| c.is_ascii_digit()) { mandantennummer } else { "10001" };
    let derived_year_u = explicit_year.map(u64::from).or_else(|| {
        moves.iter().filter(|m| m.state == MoveState::Posted && m.period_id >= 200_001)
            .map(|m| if m.period_id >= 10_000_000 { m.period_id / 10_000 } else { m.period_id / 100 })
            .max()
    });
    let derived_year = derived_year_u.map_or_else(|| year.to_string(), |y| y.to_string());
    let _ = writeln!(out, "\"EXTF\";700;21;\"Buchungsstapel\";13;{now_ts};;\"ST\";\"Statera\";\"\";{clean_berater};{clean_mandant};{derived_year}0101;4;{derived_year}0101;{derived_year}1231;\"{clean_name}\";\"ST\";1;0;0;\"EUR\";;;;;\"{skr}\";;;;\"Statera\"");
    out.push_str(DATEV_EXTF_38_COL_HEADER);
    for mv in moves.iter().filter(|m| {
        if m.state != MoveState::Posted { return false; }
        if let Some(ey) = explicit_year && m.period_id >= 200_001 {
            let my = if m.period_id >= 10_000_000 { m.period_id / 10_000 } else { m.period_id / 100 };
            return my == u64::from(ey);
        }
        true
    }) {
        let belegdatum = booking_dates
            .get(&mv.id)
            .and_then(|d| {
                let parts: Vec<&str> = d.trim().split('-').collect();
                let mm = parts.get(1).copied()?;
                let dd: String = parts.get(2)?.chars().take(2).collect();
                (parts.len() == 3 && mm.len() == 2 && mm.bytes().all(|b| b.is_ascii_digit())
                    && dd.len() == 2 && dd.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| format!("{dd}{mm}"))
            })
            .unwrap_or_else(|| {
                if mv.period_id >= 10_000_000 {
                    let mm = ((mv.period_id / 100) % 100).clamp(1, 12);
                    let dd = (mv.period_id % 100).clamp(1, 31);
                    format!("{dd:02}{mm:02}")
                } else {
                    format!("01{:02}", (mv.period_id % 100).clamp(1, 12))
                }
            });
        let debits: Vec<_> = mv.lines.iter().filter(|l| l.debit > 0).collect();
        let credits: Vec<_> = mv.lines.iter().filter(|l| l.credit > 0).collect();
        let anchor_single_debit = debits.len() == 1 && !credits.iter().any(|c| c.account_id == debits[0].account_id);
        let anchor_single_credit = credits.len() == 1 && !debits.iter().any(|d| d.account_id == credits[0].account_id);
        let (anchor_acc, paired_lines): (AccountId, Vec<(&statera_core::ledger::JournalLine, &str)>) = if anchor_single_debit {
            (debits[0].account_id, credits.into_iter().map(|l| (l, "H")).collect())
        } else if anchor_single_credit {
            (credits[0].account_id, debits.into_iter().map(|l| (l, "S")).collect())
        } else {
            let preferred_transit: AccountId = if skr == "03" { 1590 } else { 1370 };
            let clearing = [preferred_transit, 1591, 1371, 9998, 9999]
                .into_iter()
                .find(|c| !mv.lines.iter().any(|l| l.account_id == *c))
                .unwrap_or(9999);
            (clearing, mv.lines.iter().map(|l| (l, if l.debit > 0 { "S" } else { "H" })).collect())
        };
        let is_auto = |acc: AccountId| matches!(
            (skr, acc),
            ("03", 8400 | 8736 | 8300 | 8731 | 3400 | 3300 | 3123 | 3125)
                | ("04" | "42", 4400 | 4736 | 4300 | 4731 | 5400 | 5300 | 5923 | 5925)
                | ("42", 4610)
        );
        let meta = duo_meta.get(&mv.id);
        let beleglink_cell = meta.filter(|m| !m.beleglink.is_empty()).map_or_else(String::new, |m| {
            let clean: String = m.beleglink.chars().filter(|c| !matches!(c, ';' | '\r' | '\n')).take(210).collect();
            format!("\"{}\"", clean.replace('"', "\"\""))
        });
        let info_art_1 = meta.filter(|m| !m.beleginfo_art_1.is_empty())
            .map_or_else(String::new, |m| format!("\"{}\"", datev_text_cell(&m.beleginfo_art_1, 20)));
        let info_inh_1 = meta.filter(|m| !m.beleginfo_inhalt_1.is_empty())
            .map_or_else(String::new, |m| format!("\"{}\"", datev_text_cell(&m.beleginfo_inhalt_1, 210)));
        let kost1_cell = meta.filter(|m| !m.kost1.is_empty())
            .map_or_else(String::new, |m| format!("\"{}\"", datev_kost_cell(&m.kost1)));
        let kost2_cell = meta.filter(|m| !m.kost2.is_empty())
            .map_or_else(String::new, |m| format!("\"{}\"", datev_kost_cell(&m.kost2)));
        for (line, sh) in paired_lines {
            let amt = if line.debit > 0 { line.debit } else { line.credit };
            if amt == 0 { continue; }
            let bu_key = if is_auto(line.account_id) || is_auto(anchor_acc) { "40" } else { "" };
            let clean_ref = datev_text_cell(&mv.reference, 36);
            let clean_lbl = datev_text_cell(&line.label, 60);
            // Cols 1-14, 15-19 empty (5 semicolons), 20 Beleglink, 21-22 Beleginfo 1, 23-36 empty (14 semicolons), 37-38 KOST1/KOST2
            let _ = writeln!(
                out,
                "{},{:02};{sh};EUR;;;;{};{};{bu_key};{belegdatum};\"{clean_ref}\";;;\"{clean_lbl}\";;;;;;{beleglink_cell};{info_art_1};{info_inh_1};;;;;;;;;;;;;;;{kost1_cell};{kost2_cell}",
                amt / 100, amt % 100, line.account_id, anchor_acc
            );
        }
    }
    out
}

impl StateraDb {
    /// Collect per-move DATEV DUO `Beleglink` (Col 20 RFC-4122 UUID), `Beleginfo 1` (Cols 21-22), & venue `KOST1` (Col 37).
    pub fn journal_move_duo_meta(&self, company_id: CompanyId) -> Result<HashMap<u64, DatevDuoMeta>, StoreError> {
        let mut out: HashMap<u64, DatevDuoMeta> = HashMap::new();
        let cid_i = to_i64(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT vb.move_id, COALESCE(vb.venue_name, ''), COALESCE(dv.canonical_rel_path, ''), COALESCE(dv.sha3_256, ''), COALESCE(vb.doc_vault_id, 0)
             FROM vendor_bills vb
             LEFT JOIN doc_vault dv ON dv.id = vb.doc_vault_id AND dv.company_id = vb.company_id
             WHERE vb.company_id = ?1 AND vb.move_id IS NOT NULL AND vb.move_id > 0",
        )?;
        let rows = stmt.query_map(params![cid_i], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })?;
        for row in rows {
            let (mid, venue, rel_path, sha3, doc_id) = row?;
            let Ok(mid_u) = to_u64(mid) else { continue };
            let (beleglink, beleginfo_art_1, beleginfo_inhalt_1) = if doc_id > 0 || !rel_path.trim().is_empty() {
                let uuid = duo_uuid_from_seed(&sha3, doc_id.max(mid));
                let art = if rel_path.trim().is_empty() { String::new() } else { "Statera-Archiv".to_owned() };
                (format!("BEDI \"{uuid}\""), art, rel_path.trim().to_owned())
            } else {
                (String::new(), String::new(), String::new())
            };
            let kost1 = datev_kost_cell(&venue);
            if !beleglink.is_empty() || !kost1.is_empty() {
                out.insert(mid_u, DatevDuoMeta { beleglink, beleginfo_art_1, beleginfo_inhalt_1, kost1, kost2: String::new() });
            }
        }
        Ok(out)
    }

    /// Look up the original GL liability account credited when a voucher was issued, preventing orphaned balances across `1718`/`1796` switches.
    pub(crate) fn voucher_issued_liability_account(&self, company_id: CompanyId, clean_code: &str, fallback: u64) -> u64 {
        let ref_str = format!("VOUCHER-{clean_code}");
        let found: Option<i64> = self.conn_ref().query_row(
            "SELECT l.account_id FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
             WHERE l.company_id = ?1 AND m.state = 'posted' AND m.reference = ?2
               AND l.account_id IN (1718, 1796, 3272) AND l.credit_minor > 0
             ORDER BY m.id ASC LIMIT 1",
            params![i64::try_from(company_id).unwrap_or(0), ref_str],
            |r| r.get(0),
        ).ok();
        found.and_then(|v| u64::try_from(v).ok()).unwrap_or(fallback)
    }

    /// Configure the German `Mehrzweckgutschein` GL liability account (strictly matched to company's SKR preset).
    pub fn update_company_voucher_liability_account(
        &mut self,
        company_id: CompanyId,
        account_code: u64,
    ) -> Result<(), StoreError> {
        let is_skr04 = self.company_is_skr04(company_id)?;
        let allowed = if is_skr04 { matches!(account_code, 0 | 3272) } else { matches!(account_code, 0 | 1718 | 1796) };
        if !allowed {
            let expected = if is_skr04 { "0=auto or 3272 (SKR04/SKR42)" } else { "0=auto, 1718, or 1796 (SKR03)" };
            return Err(StoreError::Integrity(format!(
                "GL account {account_code} is incompatible with this company's chart preset (allowed: {expected})"
            )));
        }
        self.conn_mut().execute(
            "UPDATE companies SET voucher_liability_account = ?1 WHERE id = ?2",
            params![to_i64(account_code)?, to_i64(company_id)?],
        )?;
        Ok(())
    }
}
