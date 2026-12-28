//! CLI handlers for `statera migrate banquet-events` and `statera migrate till-export` (`v0.17.0`).

use std::fs;
use std::path::Path;

use serde_json::json;
use statera_store::bridges::{
    parse_banquet_schedule_xlsx, parse_bluepos_xlsx_bytes, parse_dsfinvk_bytes,
    parse_lightspeed_daily_csv, parse_pms_banquet_csv, parse_pms_banquet_json,
    parse_portal_payout_csv,
};
use statera_store::db::StateraDb;

pub fn run_migrate_banquet_events(
    db_path: &Path,
    company_id: u64,
    file: &Path,
    format: &str,
    default_venue: &str,
    source_model: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read(file)?;
    let fmt = format.trim().to_ascii_lowercase();
    let is_zip = raw.len() >= 2 && raw[0] == b'P' && raw[1] == b'K';
    let records = if fmt == "xlsx" || (fmt == "auto" && is_zip) {
        parse_banquet_schedule_xlsx(&raw, default_venue).map_err(|e| format!("XLSX parse error: {e}"))?
    } else {
        let text = String::from_utf8(raw)?;
        let trimmed = text.trim_start();
        if fmt == "json" || (fmt == "auto" && (trimmed.starts_with('[') || trimmed.starts_with('{'))) {
            parse_pms_banquet_json(trimmed).map_err(|e| format!("JSON parse error: {e}"))?
        } else {
            parse_pms_banquet_csv(&text, default_venue).map_err(|e| format!("CSV parse error: {e}"))?
        }
    };
    let mut db = StateraDb::open(db_path)?;
    let report = db.migrate_banquet_events_batch(company_id, source_model, &records)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

pub fn run_migrate_till_export(
    db_path: &Path,
    company_id: u64,
    kind: &str,
    file: &Path,
    default_venue: &str,
    portal: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read(file)?;
    let mut db = StateraDb::open(db_path)?;
    let k = kind.trim().to_ascii_lowercase();
    let count = match k.as_str() {
        "bluepos" => {
            let items = parse_bluepos_xlsx_bytes(&raw, default_venue).map_err(|e| format!("Bluepos parse error: {e}"))?;
            for z in &items { let _ = db.import_bluepos_z_report(company_id, z)?; }
            items.len()
        }
        "dsfinvk" => {
            let items = parse_dsfinvk_bytes(&raw, default_venue).map_err(|e| format!("DSFinV-K parse error: {e}"))?;
            for z in &items { let _ = db.import_bluepos_z_report(company_id, z)?; }
            items.len()
        }
        "lightspeed" => {
            let text = String::from_utf8(raw)?;
            let items = parse_lightspeed_daily_csv(&text, default_venue).map_err(|e| format!("Lightspeed parse error: {e}"))?;
            for s in &items { let _ = db.import_lightspeed_daily_gl(company_id, s)?; }
            items.len()
        }
        "portal-payout" | "portal_payout" => {
            let text = String::from_utf8(raw)?;
            let p_name = if portal.trim().is_empty() { "lieferando" } else { portal.trim() };
            let items = parse_portal_payout_csv(&text, p_name).map_err(|e| format!("Portal payout parse error: {e}"))?;
            for p in &items { let _ = db.reconcile_portal_payout(company_id, p)?; }
            items.len()
        }
        other => return Err(format!("unsupported till export kind '{other}' (use bluepos, dsfinvk, lightspeed, portal-payout)").into()),
    };
    println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "kind": k, "company_id": company_id, "imported": count }))?);
    Ok(())
}
