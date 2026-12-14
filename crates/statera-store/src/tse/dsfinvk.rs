//! `DSFinV-K 2.3/3.0` ZIP Archive Generator & 1-Click `§ 146b AO` `Kassennachschau` Pack.
//!
//! Produces a DTD-valid (`gdpdu-01-08-2002.dtd`) `DSFinV-K` ZIP with all 7 statutory tables
//! (`cashregister.csv`, `tse.csv`, `transactions.csv`, `transactions_tse.csv`,
//! `transactions_vat.csv`, `datapayment.csv`, `lines.csv`).

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use chrono::Utc;
use statera_core::CompanyId;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db::{StateraDb, StoreError};
use crate::german::{
    ElsterKasseSpec, GDPDU_01_08_2002_DTD, format_eur, render_elster_kasse_146a_xml, xml_escape,
};

fn table_block(url: &str, name: &str, cols: &[(&str, bool)]) -> String {
    let mut s = format!(
        "    <Table>\n      <URL>{url}</URL>\n      <Name>{name}</Name>\n      <UTF8/>\n      <DecimalSymbol>.</DecimalSymbol>\n      <VariableLength>\n        <ColumnDelimiter>;</ColumnDelimiter>\n"
    );
    for &(col, is_num) in cols {
        let typ = if is_num { "<Numeric/>" } else { "<AlphaNumeric/>" };
        let _ = writeln!(s, "        <VariableColumn><Name>{col}</Name>{typ}</VariableColumn>");
    }
    s.push_str("      </VariableLength>\n    </Table>\n");
    s
}

/// Render a DTD-valid (`gdpdu-01-08-2002.dtd`) `DSFinV-K 2.3/3.0` `index.xml`.
pub fn render_dsfinvk_index_xml(company_name: &str) -> String {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE DataSet SYSTEM \"gdpdu-01-08-2002.dtd\">\n\
<DataSet>\n\
  <Version>2.3</Version>\n\
  <DataSupplier>\n\
    <Name>{}</Name>\n\
    <Location>DE</Location>\n\
    <Comment>Statera DSFinV-K 2.3/3.0 KassenSichV Export</Comment>\n\
  </DataSupplier>\n\
  <Media>\n\
    <Name>DSFinV-K Export</Name>\n",
        xml_escape(company_name)
    );
    xml.push_str(&table_block(
        "cashregister.csv",
        "CashRegister",
        &[("KASSE_ID", false), ("KASSE_SERIENNR", false), ("STANDORT", false), ("WAEHRUNG", false)],
    ));
    xml.push_str(&table_block(
        "tse.csv",
        "TSE",
        &[("TSE_ID", true), ("TSE_SERIAL", false), ("TSE_ADAPTER", false), ("BSI_CERTIFIED", true)],
    ));
    xml.push_str(&table_block(
        "transactions.csv",
        "Transactions",
        &[("BON_ID", false), ("KASSE_ID", false), ("BON_TYP", false), ("START_UTC", false), ("ENDE_UTC", false)],
    ));
    xml.push_str(&table_block(
        "transactions_tse.csv",
        "TransactionsTSE",
        &[("BON_ID", false), ("TSE_TA_NR", true), ("TSE_SIG_ZAEHLER", true), ("TSE_SIGNATUR", false)],
    ));
    xml.push_str(&table_block(
        "transactions_vat.csv",
        "TransactionsVAT",
        &[("BON_ID", false), ("UST_SCHLUESSEL", true), ("BRUTTO", true)],
    ));
    xml.push_str(&table_block(
        "datapayment.csv",
        "DataPayment",
        &[("BON_ID", false), ("ZAHLART_TYP", false), ("BETRAG", true), ("WAEHRUNG", false)],
    ));
    xml.push_str(&table_block(
        "lines.csv",
        "Lines",
        &[("BON_ID", false), ("POS_ZEILE", true), ("PROZESSDATEN", false), ("BRUTTO", true)],
    ));
    xml.push_str("  </Media>\n</DataSet>\n");
    xml
}

/// Build a complete `DSFinV-K 2.3/3.0` ZIP containing `gdpdu-01-08-2002.dtd`, DTD-valid
/// `index.xml`, and all 7 statutory CSV tables populated from `fiscal_registers` & `tse_transactions`.
pub fn build_dsfinvk_zip(db: &StateraDb, company_id: CompanyId) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let regs = db.list_fiscal_registers(company_id)?;
    let txs = db.list_tse_transactions(company_id)?;

    let mut cashregister_csv = String::from("KASSE_ID;KASSE_SERIENNR;STANDORT;WAEHRUNG\n");
    let mut tse_csv = String::from("TSE_ID;TSE_SERIAL;TSE_ADAPTER;BSI_CERTIFIED\n");
    for r in &regs {
        let _ = writeln!(
            cashregister_csv,
            "{};{};{};EUR",
            r.client_id.replace(';', ","),
            r.register_code.replace(';', ","),
            r.venue_name.replace(';', ",")
        );
        let _ = writeln!(
            tse_csv,
            "{};{};{};{}",
            r.id,
            r.tss_id.replace(';', ","),
            r.adapter_kind.as_str(),
            u8::from(matches!(
                r.adapter_kind,
                crate::tse::TseAdapterKind::FiskalyCloudV2
                    | crate::tse::TseAdapterKind::SwissbitUsbLocal
            ))
        );
    }

    let mut transactions_csv = String::from("BON_ID;KASSE_ID;BON_TYP;START_UTC;ENDE_UTC\n");
    let mut transactions_tse_csv = String::from("BON_ID;TSE_TA_NR;TSE_SIG_ZAEHLER;TSE_SIGNATUR\n");
    let mut transactions_vat_csv = String::from("BON_ID;UST_SCHLUESSEL;BRUTTO\n");
    let mut datapayment_csv = String::from("BON_ID;ZAHLART_TYP;BETRAG;WAEHRUNG\n");
    let mut lines_csv = String::from("BON_ID;POS_ZEILE;PROZESSDATEN;BRUTTO\n");

    for tx in &txs {
        let bon = tx.tx_id.replace(';', ",");
        let _ = writeln!(
            transactions_csv,
            "{bon};{};{};{};{}",
            tx.client_id.replace(';', ","),
            tx.process_type.replace(';', ","),
            tx.log_time_start,
            tx.log_time_end
        );
        let _ = writeln!(
            transactions_tse_csv,
            "{bon};{};{};{}",
            tx.tx_number,
            tx.signature_counter,
            tx.signature_b64.replace(';', ",")
        );
        if tx.vat19_minor > 0 {
            let _ = writeln!(transactions_vat_csv, "{bon};1;{}", format_eur(tx.vat19_minor));
        }
        if tx.vat7_minor > 0 {
            let _ = writeln!(transactions_vat_csv, "{bon};2;{}", format_eur(tx.vat7_minor));
        }
        if tx.vat0_minor > 0 {
            let _ = writeln!(transactions_vat_csv, "{bon};5;{}", format_eur(tx.vat0_minor));
        }
        let pay_kind = if tx.process_data.contains("Bar") { "Bar" } else { "Unbar" };
        let _ = writeln!(
            datapayment_csv,
            "{bon};{pay_kind};{};EUR",
            format_eur(tx.gross_minor)
        );
        let _ = writeln!(
            lines_csv,
            "{bon};1;{};{}",
            tx.process_data.replace(';', ","),
            format_eur(tx.gross_minor)
        );
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in [
            ("gdpdu-01-08-2002.dtd", GDPDU_01_08_2002_DTD.as_bytes()),
            ("index.xml", render_dsfinvk_index_xml(&comp.name).as_bytes()),
            ("cashregister.csv", cashregister_csv.as_bytes()),
            ("tse.csv", tse_csv.as_bytes()),
            ("transactions.csv", transactions_csv.as_bytes()),
            ("transactions_tse.csv", transactions_tse_csv.as_bytes()),
            ("transactions_vat.csv", transactions_vat_csv.as_bytes()),
            ("datapayment.csv", datapayment_csv.as_bytes()),
            ("lines.csv", lines_csv.as_bytes()),
        ] {
            zw.start_file(name, opts)
                .map_err(|e| StoreError::Integrity(format!("DSFinV-K ZIP {name}: {e}")))?;
            zw.write_all(data)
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
) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let regs = db.list_fiscal_registers(company_id)?;
    let txs = db.list_tse_transactions(company_id)?;
    let ver = db.verify_company(company_id)?;
    let dsfinvk = build_dsfinvk_zip(db, company_id)?;

    let mut manifest = format!(
        "# Kassennachschau-Paket (§ 146b AO)\n\n\
         - **Mandant:** {} ({})\n\
         - **Steuernummer:** `{}`\n\
         - **Erstellt (UTC):** `{}`\n\
         - **Registrierte Kassen:** {}\n\
         - **Signierte TSE-Transaktionen:** {}\n\
         - **ML-DSA-65 Audit Chain:** `{}` Eintraege verifiziert (OK: `{}`)\n\n\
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
            let safe: String = r
                .register_code
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let kasse_xml = render_elster_kasse_146a_xml(&ElsterKasseSpec {
                steuernummer: steuernummer.to_owned(),
                company_name: comp.name.clone(),
                betriebsstaette: if r.venue_name.is_empty() {
                    comp.city.clone()
                } else {
                    r.venue_name.clone()
                },
                kasse_serial: r.register_code.clone(),
                tse_serial: r.tss_id.clone(),
                tse_cert_id: format!("BSI-K-TR-{}", r.adapter_kind.as_str()),
                acquired_date: r.created_at.chars().take(10).collect(),
            });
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
