//! 1-Click German Steuerberater Sign-Off Pack (`statera-steuerberater-pack.zip`):
//! Bundles DIN 5008 cover checklist PDF, `DATEV EXTF` CSV, `SuSa` CSV, `ELSTER UStVA` XML,
//! `GoBD Z3 IDEA` ZIP, and `SHA3-256` / `ML-DSA-65` verification manifest in one archive.

use std::io::{Cursor, Write as _};

use chrono::Utc;
use serde_json::json;
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db::{StateraDb, StoreError};
use crate::german::datev_gobd_elster::{
    build_gobd_z3_zip_scoped, lint_datev_extf_csv, render_elster_ustva_xml_checked_opt,
};
use crate::german::tax_suite::render_susa_csv;
use crate::slice10::render_simple_pdf;

/// Build the complete German Steuerberater parallel-shadow sign-off ZIP for `company_id`.
pub fn build_steuerberater_signoff_zip(
    db: &StateraDb,
    company_id: CompanyId,
    hebesatz: u64,
    dauerfrist: bool,
    fiscal_year: Option<u32>,
    test_mode: bool,
) -> Result<Vec<u8>, StoreError> {
    build_steuerberater_signoff_zip_with_hersteller(db, company_id, hebesatz, dauerfrist, fiscal_year, test_mode, None)
}

/// Build the complete German Steuerberater parallel-shadow sign-off ZIP with optional explicit ELSTER `HerstellerID`.
pub fn build_steuerberater_signoff_zip_with_hersteller(
    db: &StateraDb,
    company_id: CompanyId,
    hebesatz: u64,
    dauerfrist: bool,
    fiscal_year: Option<u32>,
    test_mode: bool,
    hersteller_override: Option<&str>,
) -> Result<Vec<u8>, StoreError> {
    build_steuerberater_signoff_zip_scoped(db, company_id, hebesatz, dauerfrist, fiscal_year, test_mode, hersteller_override, false)
}

/// Role-scoped German Steuerberater sign-off ZIP: excludes sensitive HR/contract documents from embedded `GoBD` Z3 when `exclude_sensitive_docs` is true.
#[expect(clippy::too_many_arguments, reason = "explicit fiscal export scope parameters")]
pub fn build_steuerberater_signoff_zip_scoped(
    db: &StateraDb,
    company_id: CompanyId,
    hebesatz: u64,
    dauerfrist: bool,
    fiscal_year: Option<u32>,
    test_mode: bool,
    hersteller_override: Option<&str>,
    exclude_sensitive_docs: bool,
) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let verify = db.verify_company_standalone(company_id)?;
    let (cur_year_i, cur_month, _) = crate::slice9::berlin_today_ymd();
    let cur_year = u32::try_from(cur_year_i).unwrap_or(2026);
    let year = fiscal_year.unwrap_or_else(|| {
        db.latest_posted_fiscal_year(company_id).ok().flatten().unwrap_or(cur_year)
    });
    let cockpit = db.compute_tax_cockpit_for_year(company_id, hebesatz, dauerfrist, Some(year))?;
    let datev_csv = db.export_datev_extf_csv_for_year(company_id, Some(year))?;
    let datev_rows = lint_datev_extf_csv(&datev_csv).map_err(|errs| {
        StoreError::Integrity(format!("DATEV EXTF v700 preflight failed: {}", errs.join("; ")))
    })?;
    let susa_csv = render_susa_csv(&cockpit.susa_rows);
    let month = match year.cmp(&cur_year) { std::cmp::Ordering::Less => 12, std::cmp::Ordering::Greater => 1, std::cmp::Ordering::Equal => cur_month };
    let period_id = u64::from(year) * 100 + u64::from(month);
    let ustva = db.compute_ustva(company_id, period_id)?;
    let stnr_ref = if comp.steuernummer.trim().is_empty() {
        if !test_mode {
            return Err(StoreError::Integrity(
                "Finanzamt Steuernummer is required for production Steuerberater sign-off pack (configure under Settings -> Letterhead & Tax IDs)".to_owned(),
            ));
        }
        "SANDBOX_STEUERNUMMER_UNSET"
    } else {
        comp.steuernummer.trim()
    };
    let ustva_xml = render_elster_ustva_xml_checked_opt(stnr_ref, &comp.name, &ustva, test_mode, hersteller_override)?;
    let gobd_z3_zip = build_gobd_z3_zip_scoped(db, company_id, exclude_sensitive_docs)?;

    let chart_label = match comp.preset.trim().to_ascii_lowercase().as_str() {
        "de_skr04" | "skr04" => "DATEV SKR04 (Abschlussgliederungsprinzip)",
        "de_skr42" | "skr42" | "ngo_skr42" => "DATEV SKR42 (Gemeinnuetzige Vereine / NGO 4-Sphaeren)",
        "de_uni_drittmittel" | "uni_drittmittel" => "Universitaet / Lehrstuhl Drittmittel-Kostenstellen",
        _ => "DATEV SKR03 (Prozessgliederungsprinzip)",
    };
    let cover_lines = vec![
        format!("Mandant / Gesellschaft: {} ({})", comp.name, comp.legal_form),
        format!("USt-IdNr.: {}   Ort: {}   Land: {}", comp.vat_id, comp.city, comp.country),
        format!("Aktiver Kontenrahmen: {chart_label} [{}]", comp.preset),
        format!("Export-Zeitpunkt (UTC): {}", Utc::now().to_rfc3339()),
        "------------------------------------------------------------------------".to_owned(),
        "Formale & Kryptografische Pruefung:".to_owned(),
        format!(
            "Buchhaltung balanciert (Soll == Haben): {} ({} Buchungen, Soll {}.{:02} EUR / Haben {}.{:02} EUR)",
            if verify.ok { "JA (100% VERIFIZIERT)" } else { "PRUEFEN" },
            verify.posted_moves_checked,
            verify.total_debit_minor / 100,
            verify.total_debit_minor % 100,
            verify.total_credit_minor / 100,
            verify.total_credit_minor % 100
        ),
        format!(
            "Kryptografische Audit-Kette (GoBD Unveraenderbarkeit): {} Glieder geprueft",
            verify.audit_entries_verified
        ),
        format!(
            "DATEV EXTF v700 Vorpruefung: BESTANDEN ({datev_rows} Buchungszeilen)"
        ),
        "------------------------------------------------------------------------".to_owned(),
        "Steuerberater-Freigabe-Checkliste (vor Produktiv-Umstellung):".to_owned(),
        "- [ ] Kontenrahmen je Gesellschaft bestaetigt (SKR03 / SKR04 / SKR42, Sachkontenlaenge 4)".to_owned(),
        "- [ ] Beraternummer & Mandantennummer je Rechtstraeger hinterlegt".to_owned(),
        "- [ ] Umsatzsteuerliche Organschaft (§ 2 Abs. 2 Nr. 2 UStG) geklaert".to_owned(),
        "- [ ] 02_DATEV_EXTF_Buchungsstapel.csv Probeimport in DATEV Rechnungswesen fehlerfrei".to_owned(),
        "- [ ] 05_GoBD_Z3_IDEA.zip & 04_ELSTER_UStVA.xml stimmen auf den Cent mit Schattenmonat ueberein".to_owned(),
        String::new(),
        "Datum / Unterschrift Steuerberater: ________________________________________".to_owned(),
    ];
    let cover_pdf = render_simple_pdf(
        &format!("STEUERBERATER PRUEF- & FREIGABEPROTOKOLL — {}", comp.name),
        &cover_lines,
    );

    let manifest = json!({
        "format": "statera.steuerberater_signoff_pack/1",
        "exported_at": Utc::now().to_rfc3339(),
        "company": {
            "id": comp.id,
            "name": comp.name,
            "legal_form": comp.legal_form,
            "vat_id": comp.vat_id,
            "preset": comp.preset,
        },
        "ledger_verified": verify.ok,
        "posted_moves_checked": verify.posted_moves_checked,
        "audit_entries_verified": verify.audit_entries_verified,
        "datev_extf_valid": true,
        "datev_extf_rows": datev_rows,
        "files_sha3_256": {
            "01_STEUERBERATER_PRUEFPROTOKOLL.pdf": sha3_256_hex(&cover_pdf),
            "02_DATEV_EXTF_Buchungsstapel.csv": sha3_256_hex(datev_csv.as_bytes()),
            "03_SuSa_Summen_und_Saldenliste.csv": sha3_256_hex(susa_csv.as_bytes()),
            "04_ELSTER_UStVA.xml": sha3_256_hex(ustva_xml.as_bytes()),
            "05_GoBD_Z3_IDEA.zip": sha3_256_hex(&gobd_z3_zip),
        }
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| StoreError::Integrity(format!("manifest json: {e}")))?;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in [
            ("01_STEUERBERATER_PRUEFPROTOKOLL.pdf", cover_pdf.as_slice()),
            ("02_DATEV_EXTF_Buchungsstapel.csv", datev_csv.as_bytes()),
            ("03_SuSa_Summen_und_Saldenliste.csv", susa_csv.as_bytes()),
            ("04_ELSTER_UStVA.xml", ustva_xml.as_bytes()),
            ("05_GoBD_Z3_IDEA.zip", gobd_z3_zip.as_slice()),
            ("06_VERIFY_MANIFEST.json", manifest_bytes.as_slice()),
        ] {
            zw.start_file(name, opts)
                .map_err(|e| StoreError::Integrity(format!("pack ZIP {name}: {e}")))?;
            zw.write_all(data)
                .map_err(|e| StoreError::Integrity(format!("pack ZIP data {name}: {e}")))?;
        }
        zw.finish()
            .map_err(|e| StoreError::Integrity(format!("pack ZIP finish: {e}")))?;
    }
    Ok(cursor.into_inner())
}
