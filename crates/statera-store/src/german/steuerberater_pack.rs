//! 1-Click German Steuerberater Sign-Off Pack (`statera-steuerberater-pack.zip`):
//! Bundles DIN 5008 cover checklist PDF, `DATEV EXTF` CSV, `SuSa` CSV, `ELSTER UStVA` XML,
//! `GoBD Z3 IDEA` ZIP, and `SHA3-256` / `ML-DSA-65` verification manifest in one archive.

use std::io::{Cursor, Write as _};

use chrono::{Datelike as _, Utc};
use serde_json::json;
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db::{StateraDb, StoreError};
use crate::german::UstvaReturn;
use crate::german::datev_gobd_elster::{
    build_gobd_z3_zip, lint_datev_extf_csv, render_elster_ustva_xml,
};
use crate::german::tax_suite::render_susa_csv;
use crate::slice10::render_simple_pdf;

/// Build the complete German Steuerberater parallel-shadow sign-off ZIP for `company_id`.
pub fn build_steuerberater_signoff_zip(
    db: &StateraDb,
    company_id: CompanyId,
    hebesatz: u64,
    dauerfrist: bool,
) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let verify = db.verify_all()?;
    let cockpit = db.compute_tax_cockpit(company_id, hebesatz, dauerfrist)?;
    let datev_csv = db.export_datev_extf_csv(company_id)?;
    let datev_check = lint_datev_extf_csv(&datev_csv);
    let datev_rows = datev_check.as_ref().copied().unwrap_or(0);
    let susa_csv = render_susa_csv(&cockpit.susa_rows);
    let year = u32::try_from(Utc::now().year()).unwrap_or(2026);
    let month = Utc::now().month();
    let ustva = UstvaReturn {
        period_id: u64::from(year) * 100 + u64::from(month),
        kz81_net19_minor: i128::from(cockpit.eur.revenue_19_net_minor),
        kz86_net7_minor: i128::from(cockpit.eur.revenue_7_net_minor),
        output_vat_minor: i128::from(cockpit.eur.vat_collected_minor),
        kz66_input_vat_minor: i128::from(cockpit.eur.vat_paid_vorsteuer_minor),
        zahllast_minor: i128::from(cockpit.ustva_zahllast_minor),
    };
    let ustva_xml = render_elster_ustva_xml(&comp.vat_id, &comp.name, &ustva, true);
    let gobd_z3_zip = build_gobd_z3_zip(db, company_id)?;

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
            "Buchhaltung balanciert (Soll == Haben): {} ({} Buchungen, Soll {} EUR / Haben {} EUR)",
            if verify.ok { "JA (100% VERIFIZIERT)" } else { "PRUEFEN" },
            verify.posted_moves_checked,
            verify.total_debit_minor / 100,
            verify.total_credit_minor / 100
        ),
        format!(
            "ML-DSA-65 Audit-Kette (GoBD Unveraenderbarkeit): {} Glieder geprueft",
            verify.audit_entries_verified
        ),
        format!(
            "DATEV EXTF v700 Vorpruefung: {} ({datev_rows} Buchungszeilen)",
            if datev_check.is_ok() { "BESTANDEN" } else { "HINWEIS PRUEFEN" }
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
        "datev_extf_valid": datev_check.is_ok(),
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
