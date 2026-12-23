//! Canonical `DSFinV-K 2.3/2.4` ZIP & Directory Generator + 1-Click `§ 146b AO` `Kassennachschau` Pack.
//!
//! Produces a DTD-valid (`gdpdu-01-08-2002.dtd`) `DSFinV-K` dataset implementing the statutory
//! DFKA/BMF CSV tables: `cashregister.csv`, `cashpointclosing.csv`, `location.csv`, `vat.csv`,
//! `tse.csv`, `transactions.csv`, `transactions_tse.csv`, `transactions_vat.csv` (`BRUTTO`/`NETTO`/`UST`),
//! `datapayment.csv`, `lines.csv`, `businesscases.csv`, `payment.csv`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::Path;

use chrono::Utc;
use statera_core::CompanyId;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db::{StateraDb, StoreError};
use crate::german::{
    ElsterKasseSpec, GDPDU_01_08_2002_DTD, render_elster_kasse_146a_xml_checked, xml_escape,
};

fn csv_clean(s: &str) -> String {
    let base = s.replace(';', ",").replace(['\r', '\n'], " ");
    let trimmed = base.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if matches!(trimmed.chars().next(), Some('=' | '+' | '-' | '@' | '\t')) {
        format!("'{base}")
    } else {
        base
    }
}

/// Sanitize cryptographic digests, Base64 ECDSA TSE signatures, and hex serials for CSV without
/// corrupting valid Base64 `+`/`-` characters via spreadsheet formula prefixes.
fn csv_crypto_cell(s: &str) -> String {
    s.trim().replace([';', '\r', '\n', '"'], "")
}

fn split_gross_net_vat(gross_minor: u64, rate_bps: u64) -> (u64, u64) {
    if rate_bps == 0 {
        return (gross_minor, 0);
    }
    let div = 10_000_u128 + u128::from(rate_bps);
    let net = u64::try_from((u128::from(gross_minor) * 10_000 + div / 2) / div).unwrap_or(gross_minor);
    (net, gross_minor.saturating_sub(net))
}

fn table_block(url: &str, name: &str, cols: &[(&str, bool)]) -> String {
    let mut s = format!(
        "    <Table>\n      <URL>{url}</URL>\n      <Name>{name}</Name>\n      <UTF8/>\n      <DecimalSymbol>.</DecimalSymbol>\n      <Range><From>2</From></Range>\n      <VariableLength>\n        <ColumnDelimiter>;</ColumnDelimiter>\n"
    );
    for &(col, is_num) in cols {
        let typ = if is_num { "<Numeric/>" } else { "<AlphaNumeric/>" };
        let _ = writeln!(s, "        <VariableColumn><Name>{col}</Name>{typ}</VariableColumn>");
    }
    s.push_str("      </VariableLength>\n    </Table>\n");
    s
}

/// Render a DTD-valid (`gdpdu-01-08-2002.dtd`) canonical `DSFinV-K 2.3/2.4` `index.xml`.
pub fn render_dsfinvk_index_xml(company_name: &str) -> String {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE DataSet SYSTEM \"gdpdu-01-08-2002.dtd\">\n\
<DataSet>\n\
  <Version>2.4</Version>\n\
  <DataSupplier>\n\
    <Name>{}</Name>\n\
    <Location>DE</Location>\n\
    <Comment>Statera DSFinV-K 2.4 KassenSichV Export</Comment>\n\
  </DataSupplier>\n\
  <Media>\n\
    <Name>DSFinV-K Export</Name>\n",
        xml_escape(company_name)
    );
    for (file, name, cols) in [
        ("cashregister.csv", "CashRegister", &[("Z_KASSE_ID", false), ("KASSE_BRAND", false), ("KASSE_MODELL", false), ("KASSE_SERIENNR", false), ("KASSE_SW_BRAND", false), ("KASSE_SW_VERSION", false), ("KASSE_BASISWAEH_CODE", false)][..]),
        ("cashpointclosing.csv", "CashPointClosing", &[("Z_KASSE_ID", false), ("Z_ERSTELLUNG", false), ("Z_NR", true), ("Z_BUCHUNGSTAG", false), ("TAXONOMIE_VERSION", false), ("Z_START_ID", false), ("Z_ENDE_ID", false)][..]),
        ("location.csv", "Location", &[("Z_KASSE_ID", false), ("Z_NR", true), ("LOC_NAME", false), ("LOC_STRASSE", false), ("LOC_PLZ", false), ("LOC_ORT", false), ("LOC_LAND", false), ("LOC_USTID", false)][..]),
        ("vat.csv", "VAT", &[("Z_KASSE_ID", false), ("Z_NR", true), ("UST_SCHLUESSEL", true), ("UST_SATZ", true), ("UST_BESCHR", false)][..]),
        ("tse.csv", "TSE", &[("Z_KASSE_ID", false), ("Z_NR", true), ("TSE_ID", true), ("TSE_SERIAL", false), ("TSE_SIG_ALGO", false), ("TSE_ZEITFORMAT", false), ("TSE_PD_ENCODING", false), ("TSE_ZERTIFIKAT_I", false)][..]),
        ("transactions.csv", "Transactions", &[("Z_KASSE_ID", false), ("Z_NR", true), ("BON_ID", false), ("BON_NR", true), ("BON_TYP", false), ("BON_STORNO", true), ("BON_START", false), ("BON_ENDE", false), ("UMS_BRUTTO", true)][..]),
        ("transactions_tse.csv", "TransactionsTSE", &[("Z_KASSE_ID", false), ("Z_NR", true), ("BON_ID", false), ("TSE_ID", true), ("TSE_TANR", true), ("TSE_TA_START", false), ("TSE_TA_ENDE", false), ("TSE_TA_VORGANGSART", false), ("TSE_TA_SIGZ", true), ("TSE_TA_SIG", false), ("TSE_VORGANGSDATEN", false)][..]),
        ("transactions_vat.csv", "TransactionsVAT", &[("Z_KASSE_ID", false), ("Z_NR", true), ("BON_ID", false), ("UST_SCHLUESSEL", true), ("BRUTTO", true), ("NETTO", true), ("UST", true)][..]),
        ("datapayment.csv", "DataPayment", &[("Z_KASSE_ID", false), ("Z_NR", true), ("BON_ID", false), ("ZAHLART_TYP", false), ("ZAHLWAEH_CODE", false), ("ZAHLWAEH_BETRAG", true), ("BASISWAEH_BETRAG", true)][..]),
        ("lines.csv", "Lines", &[("Z_KASSE_ID", false), ("Z_NR", true), ("BON_ID", false), ("POS_ZEILE", true), ("GV_TYP", false), ("UST_SCHLUESSEL", true), ("BRUTTO", true), ("NETTO", true), ("UST", true)][..]),
        ("businesscases.csv", "BusinessCases", &[("Z_KASSE_ID", false), ("Z_NR", true), ("GV_TYP", false), ("UST_SCHLUESSEL", true), ("UMS_BRUTTO", true), ("UMS_NETTO", true), ("UMS_UST", true)][..]),
        ("payment.csv", "Payment", &[("Z_KASSE_ID", false), ("Z_NR", true), ("ZAHLART_TYP", false), ("ZAHLWAEH_CODE", false), ("ZAHLWAEH_BETRAG", true), ("BASISWAEH_BETRAG", true)][..]),
    ] {
        xml.push_str(&table_block(file, name, cols));
    }
    xml.push_str("  </Media>\n</DataSet>\n");
    xml
}

pub(crate) type DsfinvkFileList = Vec<(&'static str, Vec<u8>)>;

pub(crate) fn build_dsfinvk_files(db: &StateraDb, company_id: CompanyId) -> Result<(DsfinvkFileList, u64), StoreError> {
    build_dsfinvk_files_checked(db, company_id, db.is_latched_de_prod()? || crate::slice9::FiscalMode::from_env() == crate::slice9::FiscalMode::DeProd)
}

fn build_dsfinvk_files_checked(db: &StateraDb, company_id: CompanyId, strict_prod: bool) -> Result<(DsfinvkFileList, u64), StoreError> {
    let comp = db.get_company(company_id)?;
    let regs = db.list_fiscal_registers(company_id)?;
    let txs = db.list_tse_transactions(company_id)?;
    if strict_prod {
        for r in &regs {
            let cert = super::kassenmeldung::resolve_tse_cert_id(r.adapter_kind.as_str(), &r.config_json);
            if !matches!(r.adapter_kind, super::TseAdapterKind::FiskalyCloudV2 | super::TseAdapterKind::SwissbitUsbLocal)
                || r.tss_id.trim().is_empty() || r.tss_id.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&r.tss_id)
                || cert.is_empty() || cert.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&cert)
            {
                return Err(StoreError::Conflict(format!("Production DSFinV-K export blocked: register '{}' lacks certified non-sandbox TSE serial/BSI cert ID", r.register_code)));
            }
        }
        for tx in &txs {
            if !tx.certified_bsi
                || !matches!(tx.adapter_kind, super::TseAdapterKind::FiskalyCloudV2 | super::TseAdapterKind::SwissbitUsbLocal)
                || tx.serial_number.trim().is_empty() || tx.serial_number.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&tx.serial_number)
            {
                return Err(StoreError::Conflict(format!("Production DSFinV-K export blocked: uncertified or sandbox TSE transaction '{}' present", tx.tx_id)));
            }
        }
    }
    let sessions = db.list_pos_sessions(company_id)?;
    let default_z_nr = sessions.iter().map(|s| s.id).max().unwrap_or(1);
    let default_kasse = regs.first().map_or("KASSE-1", |r| r.client_id.as_str());
    let (now_iso, today_s) = (Utc::now().to_rfc3339(), crate::slice9::pos_floor::berlin_today_and_hhmm().0);
    let today = today_s.as_str();

    // Map each TSE transaction to its owning POS session (Z_NR) via pos_receipts, falling back to session timestamps.
    let mut sess_bounds: Vec<(u64, String, Option<String>)> = Vec::new();
    {
        let mut sstmt = db.conn_ref().prepare(
            "SELECT id, opened_at, closed_at FROM pos_sessions WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        for row in sstmt.query_map(rusqlite::params![crate::db::to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
        })? {
            let (sid, op, cl) = row?;
            if let Ok(u) = u64::try_from(sid) { sess_bounds.push((u, op, cl)); }
        }
    }
    let mut sig_to_session: BTreeMap<(String, u64), u64> = BTreeMap::new();
    let mut rstmt = db.conn_ref().prepare(
        "SELECT r.session_id, r.tse_serial, r.tse_sig_counter
         FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id WHERE s.company_id = ?1",
    )?;
    for row in rstmt.query_map(rusqlite::params![crate::db::to_i64(company_id)?], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
    })? {
        let (sid, ser, ctr) = row?;
        if sid > 0 && ctr > 0 {
            sig_to_session.insert((ser.trim().to_owned(), u64::try_from(ctr).unwrap_or(0)), u64::try_from(sid).unwrap_or(1));
        }
    }
    let ts_unix = |s: &str| chrono::DateTime::parse_from_rfc3339(s.trim()).ok().map(|d| d.timestamp());
    let tx_z_nrs: Vec<u64> = txs.iter().map(|tx| {
        sig_to_session.get(&(tx.serial_number.trim().to_owned(), tx.signature_counter)).copied()
            .or_else(|| sess_bounds.iter().find(|(_, op, cl)| match (ts_unix(&tx.log_time_start), ts_unix(op)) {
                (Some(t), Some(o)) => t >= o && cl.as_deref().is_none_or(|c| ts_unix(c).map_or(tx.log_time_start.as_str() <= c, |ct| t <= ct)),
                _ => tx.log_time_start >= *op && cl.as_deref().is_none_or(|c| tx.log_time_start.as_str() <= c),
            }).map(|(sid, _, _)| *sid))
            .unwrap_or(default_z_nr)
    }).collect();

    // Collect distinct Z-closings (one per session, or synthetic Z_NR=1 when no sessions exist).
    let mut z_meta: BTreeMap<u64, (String, String)> = BTreeMap::new();
    for (sid, _, cl) in &sess_bounds {
        let erstellt = cl.clone().unwrap_or_else(|| now_iso.clone());
        let bd = crate::slice9::pos_floor::rfc3339_to_berlin_date(&erstellt);
        z_meta.insert(*sid, (erstellt, if bd.len() >= 10 { bd } else { today.to_owned() }));
    }
    for &zn in &tx_z_nrs {
        z_meta.entry(zn).or_insert_with(|| (now_iso.clone(), today.to_owned()));
    }
    if z_meta.is_empty() {
        z_meta.insert(default_z_nr, (now_iso, today.to_owned()));
    }
    let mut z_bon_bounds: BTreeMap<(String, u64), (String, String)> = BTreeMap::new();
    for (tx, &zn) in txs.iter().zip(tx_z_nrs.iter()) {
        let kid = csv_clean(&tx.client_id);
        z_bon_bounds.entry((kid, zn))
            .and_modify(|(_, last)| tx.tx_id.clone_into(last))
            .or_insert_with(|| (tx.tx_id.clone(), tx.tx_id.clone()));
    }

    let mut cashregister_csv = String::from("Z_KASSE_ID;KASSE_BRAND;KASSE_MODELL;KASSE_SERIENNR;KASSE_SW_BRAND;KASSE_SW_VERSION;KASSE_BASISWAEH_CODE\n");
    let mut cashpointclosing_csv = String::from("Z_KASSE_ID;Z_ERSTELLUNG;Z_NR;Z_BUCHUNGSTAG;TAXONOMIE_VERSION;Z_START_ID;Z_ENDE_ID\n");
    let mut location_csv = String::from("Z_KASSE_ID;Z_NR;LOC_NAME;LOC_STRASSE;LOC_PLZ;LOC_ORT;LOC_LAND;LOC_USTID\n");
    let mut vat_csv = String::from("Z_KASSE_ID;Z_NR;UST_SCHLUESSEL;UST_SATZ;UST_BESCHR\n");
    let mut tse_csv = String::from("Z_KASSE_ID;Z_NR;TSE_ID;TSE_SERIAL;TSE_SIG_ALGO;TSE_ZEITFORMAT;TSE_PD_ENCODING;TSE_ZERTIFIKAT_I\n");
    let mut reg_map: BTreeMap<u64, &crate::tse::FiscalRegisterRow> = BTreeMap::new();
    let mut reg_by_kid: BTreeMap<String, &crate::tse::FiscalRegisterRow> = BTreeMap::new();
    let mut kasse_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for r in &regs {
        reg_map.insert(r.id, r);
        let kid = csv_clean(&r.client_id);
        reg_by_kid.insert(kid.clone(), r);
        kasse_ids.insert(kid);
    }
    for tx in &txs {
        let kid = csv_clean(&tx.client_id);
        if !kid.is_empty() { kasse_ids.insert(kid); }
    }
    if kasse_ids.is_empty() {
        kasse_ids.insert(csv_clean(default_kasse));
    }
    // Emit canonical master/Z-closing tables for every active OR historical Z_KASSE_ID so joins never break.
    for kid in &kasse_ids {
        let reg_opt = reg_by_kid.get(kid).copied();
        let ser_nr = reg_opt.map_or("KASSE-1", |r| r.register_code.as_str());
        let loc_name = reg_opt.and_then(|r| (!r.venue_name.is_empty()).then_some(r.venue_name.as_str())).unwrap_or(comp.name.as_str());
        let _ = writeln!(cashregister_csv, "{kid};Statera;POS;{};Statera;{};EUR", csv_clean(ser_nr), statera_core::ota_update::compiled_release_version());
        for (&z_nr, (erstellt, bday)) in &z_meta {
            let (fb, lb) = z_bon_bounds.get(&(kid.clone(), z_nr)).map_or(("", ""), |(a, b)| (a.as_str(), b.as_str()));
            let _ = writeln!(cashpointclosing_csv, "{kid};{};{z_nr};{bday};2.4;{};{}", csv_clean(erstellt), csv_clean(fb), csv_clean(lb));
            let _ = writeln!(location_csv, "{kid};{z_nr};{};{};{};{};DE;{}", csv_clean(loc_name), csv_clean(&comp.street), csv_clean(&comp.postal_code), csv_clean(&comp.city), csv_clean(&comp.vat_id));
            for (k, rate, desc) in [(1, "19.00", "Regelsteuersatz 19%"), (2, "7.00", "Ermaessigter Steuersatz 7%"), (5, "0.00", "Steuerfrei 0%")] {
                let _ = writeln!(vat_csv, "{kid};{z_nr};{k};{rate};{desc}");
            }
        }
    }
    // Avoid phantom Fiskaly UUID TSE_ID rows: prefer observed live tx.serial_number per register, falling back to r.tss_id only when unused.
    let mut reg_has_live_tx: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    let mut tse_id_by_key: BTreeMap<(u64, String), u64> = BTreeMap::new();
    let mut tse_emitted: std::collections::BTreeSet<(String, u64, u64)> = std::collections::BTreeSet::new();
    let mut next_tse_id = 1_u64;
    for (tx, &z_nr) in txs.iter().zip(tx_z_nrs.iter()) {
        let ser = tx.serial_number.trim().to_owned();
        if ser.is_empty() { continue; }
        reg_has_live_tx.insert(tx.register_id);
        let assigned = *tse_id_by_key.entry((tx.register_id, ser.clone())).or_insert_with(|| {
            let id = next_tse_id; next_tse_id += 1; id
        });
        let kid = csv_clean(&tx.client_id);
        if tse_emitted.insert((kid.clone(), z_nr, assigned)) {
            let cert_id = reg_map.get(&tx.register_id)
                .map_or_else(String::new, |r| super::kassenmeldung::resolve_tse_cert_id(r.adapter_kind.as_str(), &r.config_json));
            let _ = writeln!(tse_csv, "{kid};{z_nr};{assigned};{};ecdsa-plain-SHA384;unixTime;UTF-8;{}", csv_crypto_cell(&ser), csv_crypto_cell(&cert_id));
        }
    }
    for r in &regs {
        if reg_has_live_tx.contains(&r.id) { continue; }
        let ser = r.tss_id.trim().to_owned();
        let assigned = *tse_id_by_key.entry((r.id, ser.clone())).or_insert_with(|| {
            let id = next_tse_id; next_tse_id += 1; id
        });
        let kid = csv_clean(&r.client_id);
        let cert_id = super::kassenmeldung::resolve_tse_cert_id(r.adapter_kind.as_str(), &r.config_json);
        for &z_nr in z_meta.keys() {
            if tse_emitted.insert((kid.clone(), z_nr, assigned)) {
                let _ = writeln!(tse_csv, "{kid};{z_nr};{assigned};{};ecdsa-plain-SHA384;unixTime;UTF-8;{}", csv_crypto_cell(&ser), csv_crypto_cell(&cert_id));
            }
        }
    }

    let fmt_signed = |minor: i128| -> String {
        let neg = if minor < 0 { "-" } else { "" };
        let abs = minor.unsigned_abs();
        format!("{neg}{}.{:02}", abs / 100, abs % 100)
    };
    let mut transactions_csv = String::from("Z_KASSE_ID;Z_NR;BON_ID;BON_NR;BON_TYP;BON_STORNO;BON_START;BON_ENDE;UMS_BRUTTO\n");
    let mut transactions_tse_csv = String::from("Z_KASSE_ID;Z_NR;BON_ID;TSE_ID;TSE_TANR;TSE_TA_START;TSE_TA_ENDE;TSE_TA_VORGANGSART;TSE_TA_SIGZ;TSE_TA_SIG;TSE_VORGANGSDATEN\n");
    let mut transactions_vat_csv = String::from("Z_KASSE_ID;Z_NR;BON_ID;UST_SCHLUESSEL;BRUTTO;NETTO;UST\n");
    let mut datapayment_csv = String::from("Z_KASSE_ID;Z_NR;BON_ID;ZAHLART_TYP;ZAHLWAEH_CODE;ZAHLWAEH_BETRAG;BASISWAEH_BETRAG\n");
    let mut lines_csv = String::from("Z_KASSE_ID;Z_NR;BON_ID;POS_ZEILE;GV_TYP;UST_SCHLUESSEL;BRUTTO;NETTO;UST\n");
    let mut bc_totals: BTreeMap<(String, u64, u8), (i128, i128, i128)> = BTreeMap::new();
    let mut pay_totals: BTreeMap<(String, u64, String), i128> = BTreeMap::new();
    let mut bon_count = 0_u64;

    for (idx, tx) in txs.iter().enumerate() {
        let z_nr = tx_z_nrs[idx];
        bon_count += 1;
        let kid = csv_clean(&tx.client_id);
        let bon = csv_clean(&tx.tx_id);
        let is_abort = tx.process_type == "AVBelegabbruch";
        let is_storno = tx.process_type == "AVBelegstorno";
        let sign: i128 = if is_storno { -1 } else { 1 };
        let bon_typ = if is_abort { "AVBelegabbruch" } else { "Beleg" };
        let gross_signed = if is_abort { 0_i128 } else { sign * i128::from(tx.gross_minor) };
        let _ = writeln!(
            transactions_csv, "{kid};{z_nr};{bon};{};{bon_typ};{};{};{};{}",
            idx + 1, u8::from(is_abort || is_storno), csv_clean(&tx.log_time_start), csv_clean(&tx.log_time_end), fmt_signed(gross_signed)
        );
        let tse_id = tse_id_by_key.get(&(tx.register_id, tx.serial_number.trim().to_owned())).copied()
            .or_else(|| reg_map.get(&tx.register_id).and_then(|r| tse_id_by_key.get(&(r.id, r.tss_id.trim().to_owned())).copied()))
            .unwrap_or(tx.register_id);
        let _ = writeln!(
            transactions_tse_csv, "{kid};{z_nr};{bon};{tse_id};{};{};{};{};{};{};{}",
            tx.tx_number, csv_clean(&tx.log_time_start), csv_clean(&tx.log_time_end),
            csv_clean(&tx.process_type), tx.signature_counter, csv_crypto_cell(&tx.signature_b64), csv_clean(&tx.process_data)
        );
        if !is_abort {
            let mut line_no = 0_u64;
            for (ust_k, rate_bps, gross_b) in [(1_u8, 1900_u64, tx.vat19_minor), (2_u8, 700_u64, tx.vat7_minor), (5_u8, 0_u64, tx.vat0_minor)] {
                if gross_b == 0 { continue; }
                line_no += 1;
                let (net_b, vat_b) = split_gross_net_vat(gross_b, rate_bps);
                let (sg, sn, sv) = (sign * i128::from(gross_b), sign * i128::from(net_b), sign * i128::from(vat_b));
                let _ = writeln!(transactions_vat_csv, "{kid};{z_nr};{bon};{ust_k};{};{};{}", fmt_signed(sg), fmt_signed(sn), fmt_signed(sv));
                let _ = writeln!(lines_csv, "{kid};{z_nr};{bon};{line_no};Umsatz;{ust_k};{};{};{}", fmt_signed(sg), fmt_signed(sn), fmt_signed(sv));
                let e = bc_totals.entry((kid.clone(), z_nr, ust_k)).or_default();
                e.0 += sg; e.1 += sn; e.2 += sv;
            }
            if tx.gross_minor > 0 {
                let mut emitted_leg = false;
                let field3 = tx.process_data.splitn(3, '^').nth(2).unwrap_or("");
                for seg in field3.split(['_', '^']) {
                    let leg_opt = seg.strip_prefix("Bar:").map(|a| ("Bar", a)).or_else(|| seg.strip_prefix("Unbar:").map(|a| ("Unbar", a)));
                    if let Some((pay_kind, amt_raw)) = leg_opt {
                        let clean_abs = csv_clean(&amt_raw.trim().trim_start_matches('-').replace(',', "."));
                        if let Some(minor) = crate::german::sepa_camt::parse_decimal_minor(&clean_abs) {
                            let sm = sign * i128::from(minor);
                            let amt_s = fmt_signed(sm);
                            let _ = writeln!(datapayment_csv, "{kid};{z_nr};{bon};{pay_kind};EUR;{amt_s};{amt_s}");
                            *pay_totals.entry((kid.clone(), z_nr, pay_kind.to_owned())).or_default() += sm;
                            emitted_leg = true;
                        }
                    }
                }
                if !emitted_leg {
                    let pay_kind = if tx.process_data.contains("^Bar:") || tx.process_data.ends_with("^Bar") { "Bar" } else { "Unbar" };
                    let sm = sign * i128::from(tx.gross_minor);
                    let amt = fmt_signed(sm);
                    let _ = writeln!(datapayment_csv, "{kid};{z_nr};{bon};{pay_kind};EUR;{amt};{amt}");
                    *pay_totals.entry((kid.clone(), z_nr, pay_kind.to_owned())).or_default() += sm;
                }
            }
        }
    }

    let mut businesscases_csv = String::from("Z_KASSE_ID;Z_NR;GV_TYP;UST_SCHLUESSEL;UMS_BRUTTO;UMS_NETTO;UMS_UST\n");
    for ((kid, z_nr, ust_k), (br, nt, us)) in bc_totals {
        let _ = writeln!(businesscases_csv, "{kid};{z_nr};Umsatz;{ust_k};{};{};{}", fmt_signed(br), fmt_signed(nt), fmt_signed(us));
    }
    let mut payment_csv = String::from("Z_KASSE_ID;Z_NR;ZAHLART_TYP;ZAHLWAEH_CODE;ZAHLWAEH_BETRAG;BASISWAEH_BETRAG\n");
    for ((kid, z_nr, kind), total) in pay_totals {
        let amt = fmt_signed(total);
        let _ = writeln!(payment_csv, "{kid};{z_nr};{kind};EUR;{amt};{amt}");
    }

    let files = vec![
        ("gdpdu-01-08-2002.dtd", GDPDU_01_08_2002_DTD.as_bytes().to_vec()),
        ("index.xml", render_dsfinvk_index_xml(&comp.name).into_bytes()),
        ("cashregister.csv", cashregister_csv.into_bytes()),
        ("cashpointclosing.csv", cashpointclosing_csv.into_bytes()),
        ("location.csv", location_csv.into_bytes()),
        ("vat.csv", vat_csv.into_bytes()),
        ("tse.csv", tse_csv.into_bytes()),
        ("transactions.csv", transactions_csv.into_bytes()),
        ("transactions_tse.csv", transactions_tse_csv.into_bytes()),
        ("transactions_vat.csv", transactions_vat_csv.into_bytes()),
        ("datapayment.csv", datapayment_csv.into_bytes()),
        ("lines.csv", lines_csv.into_bytes()),
        ("businesscases.csv", businesscases_csv.into_bytes()),
        ("payment.csv", payment_csv.into_bytes()),
    ];
    Ok((files, bon_count))
}

/// Write canonical `DSFinV-K 2.4` dataset tables + `index.xml` + DTD into `out_dir`.
pub fn export_dsfinvk_dir_canonical(db: &StateraDb, company_id: CompanyId, out_dir: &Path) -> Result<u64, StoreError> {
    std::fs::create_dir_all(out_dir).map_err(|e| StoreError::Integrity(format!("create dsfinvk dir: {e}")))?;
    let (files, count) = build_dsfinvk_files(db, company_id)?;
    for (name, bytes) in files {
        std::fs::write(out_dir.join(name), bytes).map_err(|e| StoreError::Integrity(format!("write dsfinvk {name}: {e}")))?;
    }
    Ok(count)
}

/// Build a complete canonical `DSFinV-K 2.4` ZIP containing `gdpdu-01-08-2002.dtd`, DTD-valid
/// `index.xml`, and all 12 statutory DFKA/BMF CSV tables.
pub fn build_dsfinvk_zip(db: &StateraDb, company_id: CompanyId) -> Result<Vec<u8>, StoreError> {
    build_dsfinvk_zip_checked(db, company_id, db.is_latched_de_prod()? || crate::slice9::FiscalMode::from_env() == crate::slice9::FiscalMode::DeProd)
}

pub fn build_dsfinvk_zip_checked(db: &StateraDb, company_id: CompanyId, strict_prod: bool) -> Result<Vec<u8>, StoreError> {
    let (files, _) = build_dsfinvk_files_checked(db, company_id, strict_prod)?;
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            zw.start_file(name, opts)
                .map_err(|e| StoreError::Integrity(format!("DSFinV-K ZIP {name}: {e}")))?;
            zw.write_all(&data)
                .map_err(|e| StoreError::Integrity(format!("DSFinV-K data {name}: {e}")))?;
        }
        zw.finish()
            .map_err(|e| StoreError::Integrity(format!("DSFinV-K finalize: {e}")))?;
    }
    Ok(cursor.into_inner())
}

/// 1-Click `§ 146b AO` `Kassennachschau` Inspector Pack ZIP containing:
/// - `dsfinvk-export.zip` (all 7 statutory CSVs + DTD-valid `index.xml`)
/// - Per-Kasse `elster-kassenmeldung-{code}.xml` (`§ 146a Abs. 4 AO`)
/// - `kassennachschau-manifest.md` (with live `ML-DSA-65` ledger proof & register serials)
pub fn build_kassennachschau_zip(
    db: &StateraDb,
    company_id: CompanyId,
    steuernummer: &str,
    test_mode: bool,
    hersteller_override: Option<&str>,
) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let regs = db.list_fiscal_registers(company_id)?;
    let txs = db.list_tse_transactions(company_id)?;
    let ver = db.verify_company(company_id)?;
    if !ver.ok {
        return Err(StoreError::Integrity(format!(
            "Kassennachschau export aborted: {}",
            ver.issues.join("; ")
        )));
    }
    let strict_prod = !test_mode || db.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod();
    let dsfinvk = build_dsfinvk_zip_checked(db, company_id, strict_prod)?;

    let mut manifest = format!(
        "# Kassennachschau-Paket (§ 146b AO)\n\n\
         - **Mandant:** {} ({})\n\
         - **Steuernummer:** `{}`\n\
         - **Erstellt (UTC):** `{}`\n\
         - **Registrierte Kassen:** {}\n\
         - **Signierte TSE-Transaktionen:** {}\n\
         - **Signierte Audit-Kette:** `{}` Eintraege verifiziert (OK: `{}`)\n\n\
         ## Kassen & TSE-Zuordnung\n",
        comp.name,
        comp.legal_form,
        steuernummer,
        Utc::now().to_rfc3339(),
        regs.len(),
        txs.len(),
        ver.audit_entries_verified,
        ver.ok,
    );
    for r in &regs {
        let _ = writeln!(
            manifest,
            "- `{}` (Standort: `{}`) · Adapter: `{}` · Client-ID: `{}` · TSS/Serial: `{}`",
            r.register_code,
            r.venue_name,
            r.adapter_kind.as_str(),
            r.client_id,
            r.tss_id
        );
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("dsfinvk-export.zip", opts)
            .map_err(|e| StoreError::Integrity(format!("pack dsfinvk: {e}")))?;
        zw.write_all(&dsfinvk)
            .map_err(|e| StoreError::Integrity(format!("pack dsfinvk data: {e}")))?;
        zw.start_file("kassennachschau-manifest.md", opts)
            .map_err(|e| StoreError::Integrity(format!("pack manifest: {e}")))?;
        zw.write_all(manifest.as_bytes())
            .map_err(|e| StoreError::Integrity(format!("pack manifest data: {e}")))?;
        for r in &regs {
            if strict_prod && !matches!(r.adapter_kind, super::TseAdapterKind::FiskalyCloudV2 | super::TseAdapterKind::SwissbitUsbLocal) {
                return Err(StoreError::Conflict(format!(
                    "Register '{}' uses uncertified adapter '{}' and cannot be exported in production § 146a Kassenmeldung",
                    r.register_code, r.adapter_kind.as_str()
                )));
            }
            let safe: String = r
                .register_code
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let kasse_xml = render_elster_kasse_146a_xml_checked(&ElsterKasseSpec {
                steuernummer: steuernummer.to_owned(),
                company_name: comp.name.clone(),
                betriebsstaette: if r.venue_name.is_empty() {
                    comp.city.clone()
                } else {
                    r.venue_name.clone()
                },
                kasse_serial: r.register_code.clone(),
                tse_serial: r.tss_id.clone(),
                tse_cert_id: super::kassenmeldung::resolve_tse_cert_id(
                    r.adapter_kind.as_str(),
                    &r.config_json,
                ),
                acquired_date: crate::slice9::pos_floor::rfc3339_to_berlin_date(&r.created_at),
            }, !strict_prod, hersteller_override)?;
            let fname = format!("elster-kassenmeldung-{safe}.xml");
            zw.start_file(&fname, opts)
                .map_err(|e| StoreError::Integrity(format!("pack {fname}: {e}")))?;
            zw.write_all(kasse_xml.as_bytes())
                .map_err(|e| StoreError::Integrity(format!("pack {fname} data: {e}")))?;
        }
        zw.finish()
            .map_err(|e| StoreError::Integrity(format!("pack finalize: {e}")))?;
    }
    Ok(cursor.into_inner())
}
