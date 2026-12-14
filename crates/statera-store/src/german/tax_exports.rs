//! German Tax XML / XBRL / CSV Statutory Exporters:
//! - `Anlage EÜR` ELSTER XML (`DatenArt="EUER"`)
//! - `HGB § 5b EStG` `E-Bilanz` XBRL (`de-gaap-ci`)
//! - `Summen- und Saldenliste` (`SuSa`) CSV

use std::fmt::Write as _;

use chrono::Utc;
use rusqlite::params;
use statera_core::CompanyId;
use statera_core::german_tax::elster_can_transmit;
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::tax_suite::{SusaRow, TaxCockpitSnapshot, TaxFilingRow};

fn xml_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if u32::from(c) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn csv_safe_cell(s: &str) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let prefixed = if matches!(clean.chars().next(), Some('=' | '+' | '-' | '@' | '\t')) {
        format!("'{clean}")
    } else {
        clean
    };
    prefixed.replace('"', "\"\"")
}

pub(crate) fn format_eur_dot(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Render German `Anlage EÜR` ELSTER XML (`DatenArt="EUER"`).
pub fn render_elster_euer_xml(snap: &TaxCockpitSnapshot, year: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
           <TransferHeader version=\"11\"><Verfahren>ElsterErklaerung</Verfahren><DatenArt>EUER</DatenArt>\
           <Vorgang>send-Auth</Vorgang><HerstellerID>STATERA-OSS</HerstellerID></TransferHeader>\n\
           <DatenTeil><Nutzdatenblock><Nutzdaten><AnlageEUER jahr=\"{year}\">\n\
             <Unternehmen>{name}</Unternehmen>\n\
             <Einnahmen19Netto>{r19}</Einnahmen19Netto>\n\
             <Einnahmen7Netto>{r7}</Einnahmen7Netto>\n\
             <EinnahmenSteuerfrei>{r0}</EinnahmenSteuerfrei>\n\
             <VereinnahmteUSt>{ust}</VereinnahmteUSt>\n\
             <Wareneinkauf>{goods}</Wareneinkauf>\n\
             <Personalkosten>{pers}</Personalkosten>\n\
             <SonstigeBetriebsausgaben>{ops}</SonstigeBetriebsausgaben>\n\
             <GezahlteVorsteuer>{vst}</GezahlteVorsteuer>\n\
             <SteuerlicherGewinn>{profit}</SteuerlicherGewinn>\n\
           </AnlageEUER></Nutzdaten></Nutzdatenblock></DatenTeil>\n\
         </Elster>\n",
        name = xml_esc(&snap.company_name),
        r19 = format_eur_dot(snap.eur.revenue_19_net_minor),
        r7 = format_eur_dot(snap.eur.revenue_7_net_minor),
        r0 = format_eur_dot(snap.eur.revenue_taxfree_minor),
        ust = format_eur_dot(snap.eur.vat_collected_minor),
        goods = format_eur_dot(snap.eur.goods_materials_minor),
        pers = format_eur_dot(snap.eur.personnel_minor),
        ops = format_eur_dot(snap.eur.rent_operating_minor),
        vst = format_eur_dot(snap.eur.vat_paid_vorsteuer_minor),
        profit = format_eur_dot(snap.eur.profit_minor),
    )
}

/// Render HGB `§ 5b EStG` `E-Bilanz` XBRL (`de-gaap-ci` core taxonomy) instance XML
/// with declared `iso4217` namespace and separate instant (`bs.*`) vs duration (`is.*`) contexts.
pub fn render_hgb_ebilanz_xbrl(snap: &TaxCockpitSnapshot, year: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <xbrli:xbrl xmlns:xbrli=\"http://www.xbrl.org/2003/instance\" \
         xmlns:iso4217=\"http://www.xbrl.org/2003/iso4217\" \
         xmlns:de-gaap-ci=\"http://www.xbrl.de/taxonomies/de-gaap-ci-2025-04-01\">\n\
           <xbrli:context id=\"FY{year}_INST\"><xbrli:entity><xbrli:identifier scheme=\"http://www.elster.de\">{name}</xbrli:identifier></xbrli:entity>\
           <xbrli:period><xbrli:instant>{year}-12-31</xbrli:instant></xbrli:period></xbrli:context>\n\
           <xbrli:context id=\"FY{year}_DUR\"><xbrli:entity><xbrli:identifier scheme=\"http://www.elster.de\">{name}</xbrli:identifier></xbrli:entity>\
           <xbrli:period><xbrli:startDate>{year}-01-01</xbrli:startDate><xbrli:endDate>{year}-12-31</xbrli:endDate></xbrli:period></xbrli:context>\n\
           <xbrli:unit id=\"EUR\"><xbrli:measure>iso4217:EUR</xbrli:measure></xbrli:unit>\n\
           <de-gaap-ci:bs.ass.fixAss contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{fa}</de-gaap-ci:bs.ass.fixAss>\n\
           <de-gaap-ci:bs.ass.currAss.receiv contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{inv_rec}</de-gaap-ci:bs.ass.currAss.receiv>\n\
           <de-gaap-ci:bs.ass.currAss.cashEquiv contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{cash}</de-gaap-ci:bs.ass.currAss.cashEquiv>\n\
           <de-gaap-ci:bs.ass contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{akt}</de-gaap-ci:bs.ass>\n\
           <de-gaap-ci:bs.eqLiab.equity contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{eq}</de-gaap-ci:bs.eqLiab.equity>\n\
           <de-gaap-ci:bs.eqLiab.liab contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{liab}</de-gaap-ci:bs.eqLiab.liab>\n\
           <de-gaap-ci:bs.eqLiab contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{pas}</de-gaap-ci:bs.eqLiab>\n\
           <de-gaap-ci:is.netIncome contextRef=\"FY{year}_DUR\" unitRef=\"EUR\" decimals=\"2\">{net}</de-gaap-ci:is.netIncome>\n\
         </xbrli:xbrl>\n",
        name = xml_esc(&snap.company_name),
        fa = format_eur_dot(snap.bilanz.fixed_assets_minor),
        inv_rec = format_eur_dot(snap.bilanz.inventory_receivables_minor),
        cash = format_eur_dot(snap.bilanz.cash_and_bank_minor),
        akt = format_eur_dot(snap.bilanz.total_aktiva_minor),
        eq = format_eur_dot(snap.bilanz.equity_and_profit_minor),
        liab = format_eur_dot(snap.bilanz.liabilities_and_vat_minor),
        pas = format_eur_dot(snap.bilanz.total_passiva_minor),
        net = format_eur_dot(snap.eur.profit_minor),
    )
}

/// Render German `Summen- und Saldenliste` (`SuSa`) CSV with spreadsheet formula neutralization.
pub fn render_susa_csv(rows: &[SusaRow]) -> String {
    let mut out = String::from("Konto;Bezeichnung;Soll_EUR;Haben_EUR;Saldo_EUR\n");
    for r in rows {
        let _ = writeln!(
            out,
            "{};\"{}\";{};{};{}",
            r.account_code,
            csv_safe_cell(&r.name_de),
            format_eur_dot(i64::try_from(r.debit_minor).unwrap_or(0)),
            format_eur_dot(i64::try_from(r.credit_minor).unwrap_or(0)),
            format_eur_dot(r.balance_minor)
        );
    }
    out
}

impl StateraDb {
    /// Stage a tax filing (Step 1 of Lean-proved 2-step ELSTER gate) and seal SHA3-256 into `ML-DSA-65`.
    pub fn stage_tax_filing(
        &mut self,
        company_id: CompanyId,
        filing_kind: &str,
        period_label: &str,
        tax_due_minor: i64,
        xml_payload: &str,
        prepared_by: &str,
    ) -> Result<TaxFilingRow, StoreError> {
        let sha3 = sha3_256_hex(xml_payload.as_bytes());
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO tax_filings
             (company_id, filing_kind, period_label, status, tax_due_minor, xml_payload, xml_sha3_hex,
              transfer_ticket, eric_mode, prepared_by, created_at, submitted_at)
             VALUES (?1, ?2, ?3, 'awaiting_confirm', ?4, ?5, ?6, '', 'mein_elster_xml', ?7, ?8, '')",
            params![
                to_i64(company_id)?,
                filing_kind.trim(),
                period_label.trim(),
                tax_due_minor,
                xml_payload,
                sha3,
                prepared_by.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit_msg = format!("filing={id}|kind={filing_kind}|period={period_label}|sha3={sha3}");
        signer.append_tx(&tx, "tax.filing_staged", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok(TaxFilingRow {
            id,
            company_id,
            filing_kind: filing_kind.trim().to_owned(),
            period_label: period_label.trim().to_owned(),
            status: "awaiting_confirm".to_owned(),
            tax_due_minor,
            xml_sha3_hex: sha3,
            transfer_ticket: String::new(),
            eric_mode: "mein_elster_xml".to_owned(),
            prepared_by: prepared_by.trim().to_owned(),
            created_at: now,
            submitted_at: String::new(),
        })
    }

    /// Atomically claim a staged tax filing (`awaiting_confirm` -> `submitting`) BEFORE live `ERiC`
    /// transmission so concurrent requests can never double-submit to Finanzamt.
    pub fn claim_tax_filing_for_submission(
        &mut self,
        company_id: CompanyId,
        filing_id: u64,
    ) -> Result<(String, String), StoreError> {
        let ver = self.verify_company(company_id)?;
        if !ver.ok {
            return Err(StoreError::Integrity(
                "Blocked by Lean 4 gate: ledger must verify ok before submission".to_owned(),
            ));
        }
        let changed = self.conn_ref().execute(
            "UPDATE tax_filings SET status = 'submitting'
             WHERE company_id = ?1 AND id = ?2 AND status = 'awaiting_confirm'",
            params![to_i64(company_id)?, to_i64(filing_id)?],
        )?;
        if changed == 0 {
            let f = self.get_tax_filing_by_id(company_id, filing_id)?;
            return Err(StoreError::Conflict(format!(
                "tax filing #{filing_id} cannot be submitted (status={})",
                f.status
            )));
        }
        self.get_tax_filing_xml(company_id, filing_id)
    }

    /// Release or flag a claimed `submitting` filing (`awaiting_confirm` on pre-send reject; `submission_uncertain` on network error).
    pub fn set_tax_filing_claim_status(
        &mut self,
        company_id: CompanyId,
        filing_id: u64,
        next_status: &str,
    ) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE tax_filings SET status = ?1 WHERE company_id = ?2 AND id = ?3 AND status = 'submitting'",
            params![next_status, to_i64(company_id)?, to_i64(filing_id)?],
        )?;
        Ok(())
    }

    /// Finalize Step 2 (Explicit Owner Confirm) mirroring `GermanTaxFiling.lean::elsterCanTransmit`.
    pub fn mark_tax_filing_submitted(
        &mut self,
        company_id: CompanyId,
        filing_id: u64,
        eric_mode: &str,
        transfer_ticket: &str,
    ) -> Result<TaxFilingRow, StoreError> {
        let ver = self.verify_company(company_id)?;
        let clean_ticket = transfer_ticket.trim();
        if !elster_can_transmit(!clean_ticket.is_empty(), true, ver.ok) {
            return Err(StoreError::Integrity(
                "Blocked by Lean 4 ELSTER gate: valid transfer ticket and verified balanced ledger required".to_owned(),
            ));
        }
        let target_status = if eric_mode == "eric_sidecar" || eric_mode == "mein_elster_ticket_recorded" {
            "submitted"
        } else {
            "sealed_for_manual_upload"
        };
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE tax_filings SET status = ?1, eric_mode = ?2, transfer_ticket = ?3, submitted_at = ?4
             WHERE company_id = ?5 AND id = ?6 AND status IN ('awaiting_confirm', 'submitting')",
            params![
                target_status,
                eric_mode,
                clean_ticket,
                now,
                to_i64(company_id)?,
                to_i64(filing_id)?
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::Conflict(format!(
                "tax filing #{filing_id} not found or already finalized"
            )));
        }
        let audit_msg = format!(
            "filing={filing_id}|status={target_status}|mode={eric_mode}|ticket={clean_ticket}"
        );
        signer.append_tx(&tx, "tax.filing_submitted", audit_msg.as_bytes())?;
        tx.commit()?;
        self.get_tax_filing_by_id(company_id, filing_id)
    }

    pub fn get_tax_filing_by_id(
        &self,
        company_id: CompanyId,
        filing_id: u64,
    ) -> Result<TaxFilingRow, StoreError> {
        let (id, fk, pl, st, due, sha, tk, em, pb, ca, sa): (
            i64,
            String,
            String,
            String,
            i64,
            String,
            String,
            String,
            String,
            String,
            String,
        ) = self
            .conn_ref()
            .query_row(
                "SELECT id, filing_kind, period_label, status, tax_due_minor, xml_sha3_hex,
                        transfer_ticket, eric_mode, prepared_by, created_at, submitted_at
                 FROM tax_filings WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(filing_id)?],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                    ))
                },
            )
            .map_err(|_| StoreError::NotFound(format!("tax filing #{filing_id}")))?;
        Ok(TaxFilingRow {
            id: to_u64(id)?,
            company_id,
            filing_kind: fk,
            period_label: pl,
            status: st,
            tax_due_minor: due,
            xml_sha3_hex: sha,
            transfer_ticket: tk,
            eric_mode: em,
            prepared_by: pb,
            created_at: ca,
            submitted_at: sa,
        })
    }

    pub fn get_tax_filing_xml(
        &self,
        company_id: CompanyId,
        filing_id: u64,
    ) -> Result<(String, String), StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT filing_kind, xml_payload FROM tax_filings WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(filing_id)?],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(|_| StoreError::NotFound(format!("tax filing #{filing_id}")))
    }

    pub fn list_tax_filings(&self, company_id: CompanyId) -> Result<Vec<TaxFilingRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, filing_kind, period_label, status, tax_due_minor, xml_sha3_hex,
                    transfer_ticket, eric_mode, prepared_by, created_at, submitted_at
             FROM tax_filings WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, fk, pl, st, due, sha, tk, em, pb, ca, sa) = item?;
            out.push(TaxFilingRow {
                id: to_u64(id)?,
                company_id,
                filing_kind: fk,
                period_label: pl,
                status: st,
                tax_due_minor: due,
                xml_sha3_hex: sha,
                transfer_ticket: tk,
                eric_mode: em,
                prepared_by: pb,
                created_at: ca,
                submitted_at: sa,
            });
        }
        Ok(out)
    }
}
