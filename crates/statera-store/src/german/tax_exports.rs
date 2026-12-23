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
    let trimmed = clean.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let prefixed = if matches!(trimmed.chars().next(), Some('=' | '+' | '-' | '@' | '\t')) {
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

/// Resolve ELSTER `HerstellerID`: fails closed in production (`!test_mode`) unless a valid non-test
/// 5-digit ID (explicit override or `STATERA_ELSTER_HERSTELLER_ID`, distinct from public test ID `74931`) is configured.
pub fn resolve_elster_hersteller_id_opt(
    override_id: Option<&str>,
    test_mode: bool,
) -> Result<String, crate::db::StoreError> {
    let env_id = std::env::var("STATERA_ELSTER_HERSTELLER_ID").ok();
    let cand = override_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_id.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    if let Some(t) = cand
        && t.len() == 5
        && t.bytes().all(|b| b.is_ascii_digit())
        && (test_mode || t != "74931")
    {
        return Ok(t.to_owned());
    }
    if test_mode {
        Ok("74931".to_owned())
    } else {
        Err(crate::db::StoreError::Conflict(
            "Production ELSTER export requires a registered 5-digit STATERA_ELSTER_HERSTELLER_ID (public test ID 74931 is forbidden in de_prod)".to_owned(),
        ))
    }
}

pub fn resolve_elster_hersteller_id(test_mode: bool) -> Result<String, crate::db::StoreError> {
    resolve_elster_hersteller_id_opt(None, test_mode)
}

/// Render German `Anlage EÜR` preview XML (`DatenArt="EUER"`).
pub fn render_elster_euer_xml(snap: &TaxCockpitSnapshot, year: u32) -> String {
    let hersteller_id = resolve_elster_hersteller_id(true).unwrap_or_else(|_| "74931".to_owned());
    render_elster_euer_xml_with_id(snap, year, "", true, &hersteller_id)
}

/// Render German `Anlage EÜR` ELSTER XML with strict `de_prod` `HerstellerID` verification.
pub fn render_elster_euer_xml_checked(snap: &TaxCockpitSnapshot, year: u32, test_mode: bool) -> Result<String, crate::db::StoreError> {
    render_elster_euer_xml_checked_opt(snap, year, test_mode, None)
}

pub fn render_elster_euer_xml_checked_opt(
    snap: &TaxCockpitSnapshot,
    year: u32,
    test_mode: bool,
    hersteller_override: Option<&str>,
) -> Result<String, crate::db::StoreError> {
    render_elster_euer_xml_checked_full(snap, year, "", test_mode, hersteller_override)
}

pub fn render_elster_euer_xml_checked_full(
    snap: &TaxCockpitSnapshot,
    year: u32,
    steuernummer: &str,
    test_mode: bool,
    hersteller_override: Option<&str>,
) -> Result<String, crate::db::StoreError> {
    let hid = resolve_elster_hersteller_id_opt(hersteller_override, test_mode)?;
    let clean_stnr = if test_mode && (steuernummer.trim().is_empty() || steuernummer == "SANDBOX_STEUERNUMMER_UNSET") {
        steuernummer.to_owned()
    } else {
        crate::german::datev_gobd_elster::validate_elster_steuernummer(steuernummer, test_mode)?
    };
    Ok(render_elster_euer_xml_with_id(snap, year, &clean_stnr, test_mode, &hid))
}

fn render_elster_euer_xml_with_id(snap: &TaxCockpitSnapshot, year: u32, steuernummer: &str, test_mode: bool, hersteller_id: &str) -> String {
    let tm = if test_mode { "<Testmerker>700000004</Testmerker>" } else { "" };
    let digits: String = steuernummer.chars().filter(char::is_ascii_digit).take(4).collect();
    let bufa = if test_mode { "9198" } else if digits.len() == 4 { digits.as_str() } else { "9198" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Statera Anlage EUER internal preview summary (verify cash-basis Zufluss/Abfluss & map via ERiC/Steuerberater before live ElsterErklaerung transmission) -->\n\
         <Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
           <TransferHeader version=\"11\"><Verfahren>ElsterErklaerung</Verfahren><DatenArt>EUER</DatenArt>\
           <Vorgang>send-Auth</Vorgang>{tm}<HerstellerID>{hersteller_id}</HerstellerID></TransferHeader>\n\
           <DatenTeil><Nutzdatenblock><NutzdatenHeader version=\"11\"><NutzdatenTicket>EUER-{year}</NutzdatenTicket><Empfaenger id=\"F\">{bufa}</Empfaenger></NutzdatenHeader><Nutzdaten><AnlageEUER jahr=\"{year}\" preview=\"true\">\n\
             <Steuernummer>{stnr}</Steuernummer>\n\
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
        stnr = xml_esc(steuernummer),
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

/// Render HGB `§ 5b EStG` `E-Bilanz` XBRL (`de-gcd` + `de-gaap-ci` preview summary).
pub fn render_hgb_ebilanz_xbrl(snap: &TaxCockpitSnapshot, year: u32) -> String {
    render_hgb_ebilanz_xbrl_with_stnr(snap, year, "")
}

pub fn render_hgb_ebilanz_xbrl_with_stnr(snap: &TaxCockpitSnapshot, year: u32, steuernummer: &str) -> String {
    let stnr_digits: String = steuernummer.chars().filter(char::is_ascii_digit).collect();
    let entity_id = if stnr_digits.is_empty() { "UNCONFIGURED-STNR".to_owned() } else { stnr_digits };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Statera HGB E-Bilanz XBRL preview summary (attach full de-gaap-ci & de-gcd taxonomy via ERiC/Steuerberater before live transmission) -->\n\
         <xbrli:xbrl xmlns:xbrli=\"http://www.xbrl.org/2003/instance\" \
         xmlns:link=\"http://www.xbrl.org/2003/linkbase\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         xmlns:iso4217=\"http://www.xbrl.org/2003/iso4217\" \
         xmlns:de-gcd=\"http://www.xbrl.de/taxonomies/de-gcd-2025-04-01\" \
         xmlns:de-gaap-ci=\"http://www.xbrl.de/taxonomies/de-gaap-ci-2025-04-01\">\n\
           <link:schemaRef xlink:type=\"simple\" xlink:href=\"http://www.xbrl.de/taxonomies/de-gaap-ci-2025-04-01/de-gaap-ci-2025-04-01-shell-fiscal.xsd\"/>\n\
           <xbrli:context id=\"FY{year}_INST\"><xbrli:entity><xbrli:identifier scheme=\"http://www.elster.de\">{entity_id}</xbrli:identifier></xbrli:entity>\
           <xbrli:period><xbrli:instant>{year}-12-31</xbrli:instant></xbrli:period></xbrli:context>\n\
           <xbrli:context id=\"FY{year}_DUR\"><xbrli:entity><xbrli:identifier scheme=\"http://www.elster.de\">{entity_id}</xbrli:identifier></xbrli:entity>\
           <xbrli:period><xbrli:startDate>{year}-01-01</xbrli:startDate><xbrli:endDate>{year}-12-31</xbrli:endDate></xbrli:period></xbrli:context>\n\
           <xbrli:unit id=\"EUR\"><xbrli:measure>iso4217:EUR</xbrli:measure></xbrli:unit>\n\
           <de-gcd:genInfo.company.id.name contextRef=\"FY{year}_DUR\">{name}</de-gcd:genInfo.company.id.name>\n\
           <de-gcd:genInfo.report.id.reportType contextRef=\"FY{year}_DUR\">JA</de-gcd:genInfo.report.id.reportType>\n\
           <de-gaap-ci:bs.ass.fixAss contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{fa}</de-gaap-ci:bs.ass.fixAss>\n\
           <de-gaap-ci:bs.ass.currAss.receiv contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{inv_rec}</de-gaap-ci:bs.ass.currAss.receiv>\n\
           <de-gaap-ci:bs.ass.currAss.cashEquiv contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{cash}</de-gaap-ci:bs.ass.currAss.cashEquiv>\n\
           <de-gaap-ci:bs.ass contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{akt}</de-gaap-ci:bs.ass>\n\
           <de-gaap-ci:bs.eqLiab.equity contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{eq}</de-gaap-ci:bs.eqLiab.equity>\n\
           <de-gaap-ci:bs.eqLiab.liab contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{liab}</de-gaap-ci:bs.eqLiab.liab>\n\
           <de-gaap-ci:bs.eqLiab contextRef=\"FY{year}_INST\" unitRef=\"EUR\" decimals=\"2\">{pas}</de-gaap-ci:bs.eqLiab>\n\
           <de-gaap-ci:is.netIncome contextRef=\"FY{year}_DUR\" unitRef=\"EUR\" decimals=\"2\">{net}</de-gaap-ci:is.netIncome>\n\
         </xbrli:xbrl>\n",
        entity_id = xml_esc(&entity_id),
        name = xml_esc(&snap.company_name),
        fa = format_eur_dot(snap.bilanz.fixed_assets_minor),
        inv_rec = format_eur_dot(snap.bilanz.inventory_receivables_minor),
        cash = format_eur_dot(snap.bilanz.cash_and_bank_minor),
        akt = format_eur_dot(snap.bilanz.total_aktiva_minor),
        eq = format_eur_dot(snap.bilanz.equity_and_profit_minor),
        liab = format_eur_dot(snap.bilanz.liabilities_and_vat_minor),
        pas = format_eur_dot(snap.bilanz.total_passiva_minor),
        net = format_eur_dot(snap.bilanz.net_income_minor),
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
    /// Return the latest fiscal year present in posted `journal_moves` for `company_id`.
    pub fn latest_posted_fiscal_year(&self, company_id: CompanyId) -> Result<Option<u32>, StoreError> {
        let max_y: Option<i64> = self.conn_ref().query_row(
            "SELECT MAX(CASE WHEN period_id >= 10000000 THEN CAST(period_id / 10000 AS INTEGER)
                             WHEN period_id >= 200001 THEN CAST(period_id / 100 AS INTEGER)
                             ELSE NULL END)
             FROM journal_moves WHERE company_id = ?1 AND state = 'posted' AND COALESCE(source_model, '') != 'hgb_consolidation'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        Ok(max_y.and_then(|y| u32::try_from(y).ok()))
    }

    /// Cumulative trial balance up to and including `fiscal_year` (`<= YYYY-12-31`) for HGB instant Balance Sheets.
    pub fn trial_balance_up_to_year(
        &self,
        company_id: CompanyId,
        fiscal_year: Option<u32>,
    ) -> Result<Vec<crate::db::TrialBalanceRow>, StoreError> {
        let Some(y) = fiscal_year else {
            return self.trial_balance_for_year(company_id, None);
        };
        let y64 = i64::from(y);
        let month_max = y64 * 100 + 12;
        let day_max = y64 * 10_000 + 1231;
        let mut stmt = self.conn_ref().prepare(
            "SELECT l.account_id, COALESCE(a.name_en, 'Account ' || l.account_id),
                    SUM(l.debit_minor), SUM(l.credit_minor)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation'
               AND ((m.period_id < 10000000 AND m.period_id <= ?2) OR (m.period_id >= 10000000 AND m.period_id <= ?3))
             GROUP BY l.account_id ORDER BY l.account_id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, month_max, day_max], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (aid, name, deb, cred) = r?;
            let code = crate::db::to_u64(aid)?;
            out.push(crate::db::TrialBalanceRow {
                account_id: code, code, name,
                debit_minor: crate::db::to_u64(deb)?, credit_minor: crate::db::to_u64(cred)?,
            });
        }
        Ok(out)
    }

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
        signer.append_tx_company(&tx, company_id, "tax.filing_staged", audit_msg.as_bytes())?;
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
                "Blocked: ledger integrity verification must pass before tax submission".to_owned(),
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
                "Blocked: valid ELSTER transfer ticket and verified balanced ledger required".to_owned(),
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
        signer.append_tx_company(&tx, company_id, "tax.filing_submitted", audit_msg.as_bytes())?;
        tx.commit()?;
        self.get_tax_filing_by_id(company_id, filing_id)
    }

    pub fn get_tax_filing_by_id(&self, company_id: CompanyId, filing_id: u64) -> Result<TaxFilingRow, StoreError> {
        let (id, fk, pl, st, due, sha, tk, em, pb, ca, sa): (i64, String, String, String, i64, String, String, String, String, String, String) = self
            .conn_ref()
            .query_row(
                "SELECT id, filing_kind, period_label, status, tax_due_minor, xml_sha3_hex,
                        transfer_ticket, eric_mode, prepared_by, created_at, submitted_at
                 FROM tax_filings WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(filing_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?)),
            )
            .map_err(|_| StoreError::NotFound(format!("tax filing #{filing_id}")))?;
        Ok(TaxFilingRow {
            id: to_u64(id)?, company_id, filing_kind: fk, period_label: pl, status: st,
            tax_due_minor: due, xml_sha3_hex: sha, transfer_ticket: tk, eric_mode: em,
            prepared_by: pb, created_at: ca, submitted_at: sa,
        })
    }

    pub fn get_tax_filing_xml(&self, company_id: CompanyId, filing_id: u64) -> Result<(String, String), StoreError> {
        self.conn_ref().query_row(
            "SELECT filing_kind, xml_payload FROM tax_filings WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(filing_id)?],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        ).map_err(|_| StoreError::NotFound(format!("tax filing #{filing_id}")))
    }

    pub fn list_tax_filings(&self, company_id: CompanyId) -> Result<Vec<TaxFilingRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, filing_kind, period_label, status, tax_due_minor, xml_sha3_hex,
                    transfer_ticket, eric_mode, prepared_by, created_at, submitted_at
             FROM tax_filings WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?,
                r.get::<_, String>(8)?, r.get::<_, String>(9)?, r.get::<_, String>(10)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, fk, pl, st, due, sha, tk, em, pb, ca, sa) = item?;
            out.push(TaxFilingRow {
                id: to_u64(id)?, company_id, filing_kind: fk, period_label: pl, status: st,
                tax_due_minor: due, xml_sha3_hex: sha, transfer_ticket: tk, eric_mode: em,
                prepared_by: pb, created_at: ca, submitted_at: sa,
            });
        }
        Ok(out)
    }
}
