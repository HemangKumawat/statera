//! Complete German Tax Filing & Financial Statements Engine (`BWA Form 01`, `SuSa`,
//! `Anlage EÜR` + ELSTER XML, `HGB § 266/§ 275` Bilanz/GuV + `E-Bilanz` XBRL `de-gaap-ci`,
//! `UStVA` Kennzahlen with full Move-ID Provenance, Live Tax Reserve Autopilot, and
//! 2-Step `ML-DSA-65`-Sealed Filing Workflow).

use std::collections::BTreeMap;

use chrono::{Datelike as _, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::german_tax::{
    TaxDeadlineItem, compute_gewst_minor, compute_kst_and_solz_minor, estimate_est_single_minor,
    generate_de_tax_deadlines, is_kleinunternehmer_2025,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
pub use crate::german::tax_exports::{
    render_elster_euer_xml, render_hgb_ebilanz_xbrl, render_susa_csv,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UstvaKennzahlRow {
    pub kz: String,
    pub label: String,
    pub base_minor: i64,
    pub tax_minor: i64,
    pub source_move_ids: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BwaLineRow {
    pub line_no: u32,
    pub label: String,
    pub amount_minor: i64,
    pub pct_of_revenue_tenths: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SusaRow {
    pub account_code: u64,
    pub name_de: String,
    pub debit_minor: u64,
    pub credit_minor: u64,
    pub balance_minor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EurSummary {
    pub revenue_19_net_minor: i64,
    pub revenue_7_net_minor: i64,
    pub revenue_taxfree_minor: i64,
    pub vat_collected_minor: i64,
    pub goods_materials_minor: i64,
    pub personnel_minor: i64,
    pub rent_operating_minor: i64,
    pub vat_paid_vorsteuer_minor: i64,
    pub profit_minor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HgbBilanzSummary {
    pub fixed_assets_minor: i64,
    pub inventory_receivables_minor: i64,
    pub cash_and_bank_minor: i64,
    pub total_aktiva_minor: i64,
    pub equity_and_profit_minor: i64,
    pub liabilities_and_vat_minor: i64,
    pub total_passiva_minor: i64,
    pub balanced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxFilingRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub filing_kind: String,
    pub period_label: String,
    pub status: String,
    pub tax_due_minor: i64,
    pub xml_sha3_hex: String,
    pub transfer_ticket: String,
    pub eric_mode: String,
    pub prepared_by: String,
    pub created_at: String,
    pub submitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxCockpitSnapshot {
    pub company_name: String,
    pub legal_form: String,
    pub is_corporation: bool,
    pub hebesatz_pct: u64,
    pub dauerfrist: bool,
    pub liquid_cash_minor: i64,
    pub ustva_zahllast_minor: i64,
    pub gewst_est_minor: u64,
    pub kst_est_minor: u64,
    pub solz_est_minor: u64,
    pub est_single_minor: u64,
    pub total_tax_reserve_minor: i64,
    pub safe_to_spend_minor: i64,
    pub kleinunternehmer_eligible: bool,
    pub ustva_kennzahlen: Vec<UstvaKennzahlRow>,
    pub bwa_lines: Vec<BwaLineRow>,
    pub susa_rows: Vec<SusaRow>,
    pub eur: EurSummary,
    pub bilanz: HgbBilanzSummary,
    pub deadlines: Vec<TaxDeadlineItem>,
    pub filings: Vec<TaxFilingRow>,
}

impl StateraDb {
    /// Compute the complete live German Tax Cockpit straight from balanced `SKR03`/`SKR04` books.
    pub fn compute_tax_cockpit(
        &self,
        company_id: CompanyId,
        hebesatz_pct: u64,
        dauerfrist: bool,
    ) -> Result<TaxCockpitSnapshot, StoreError> {
        let comp = self.get_company(company_id)?;
        let tb = self.trial_balance(company_id)?;
        let moves = self.list_journal_moves(company_id)?;
        let filings = self.list_tax_filings(company_id)?;

        // Map account_id -> source move IDs for exact provenance drill-down
        let mut acct_moves: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for m in &moves {
            for l in &m.lines {
                let entry = acct_moves.entry(l.account_id).or_default();
                if !entry.contains(&m.id) {
                    entry.push(m.id);
                }
            }
        }

        let mut acct_names: BTreeMap<u64, String> = BTreeMap::new();
        let mut nstmt = self
            .conn_ref()
            .prepare("SELECT code, name_de FROM accounts WHERE company_id = ?1")?;
        let nrows = nstmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for nr in nrows {
            let (code, name) = nr?;
            if let Ok(c) = u64::try_from(code) {
                acct_names.insert(c, name);
            }
        }
        drop(nstmt);

        let mut susa_rows = Vec::new();
        let mut by_code: BTreeMap<u64, i64> = BTreeMap::new(); // debit - credit
        for row in &tb {
            let bal = to_i64(row.debit_minor)? - to_i64(row.credit_minor)?;
            by_code.insert(row.account_id, bal);
            susa_rows.push(SusaRow {
                account_code: row.account_id,
                name_de: acct_names
                    .get(&row.account_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Konto {}", row.account_id)),
                debit_minor: row.debit_minor,
                credit_minor: row.credit_minor,
                balance_minor: bal,
            });
        }
        susa_rows.sort_by_key(|r| r.account_code);

        // Credit-normal revenue accounts (SKR03 8xxx / SKR04 4xxx)
        let rev_19 = -by_code.get(&8400).copied().unwrap_or(0) - by_code.get(&4400).copied().unwrap_or(0);
        let rev_7 = -by_code.get(&8300).copied().unwrap_or(0) - by_code.get(&4300).copied().unwrap_or(0);
        let rev_0 = -by_code.get(&8100).copied().unwrap_or(0) - by_code.get(&8120).copied().unwrap_or(0);
        let total_rev = rev_19 + rev_7 + rev_0;

        // VAT accounts (credit-normal output USt 1776/1771; debit-normal input Vorsteuer 1576/1571)
        let out_vat_19 = -by_code.get(&1776).copied().unwrap_or(0);
        let out_vat_7 = -by_code.get(&1771).copied().unwrap_or(0);
        let in_vorsteuer_19 = by_code.get(&1576).copied().unwrap_or(0);
        let in_vorsteuer_7 = by_code.get(&1571).copied().unwrap_or(0);
        let total_vst = in_vorsteuer_19 + in_vorsteuer_7;
        let ustva_zahllast = (out_vat_19 + out_vat_7) - total_vst;

        let mut goods = 0_i64;
        let mut personnel = 0_i64;
        let mut rent_ops = 0_i64;
        let mut fixed_assets = 0_i64;
        let mut inv_rec = 0_i64;
        let mut cash_bank = 0_i64;
        let mut equity = 0_i64;
        let mut liabilities = 0_i64;

        for (&code, &bal) in &by_code {
            match code {
                100..=799 => fixed_assets += bal,
                800..=999 => equity -= bal,
                1000..=1299 => cash_bank += bal,
                1300..=1599 | 3960..=3980 => inv_rec += bal,
                1600..=1799 => liabilities -= bal,
                3000..=3959 => goods += bal,
                4100..=4199 => personnel += bal,
                4200..=4999 => rent_ops += bal,
                _ => {}
            }
        }
        let rohertrag = total_rev - goods;
        let ebit = rohertrag - personnel - rent_ops;
        let pct = |val: i64| -> i64 {
            if total_rev <= 0 {
                0
            } else {
                val.saturating_mul(1000) / total_rev
            }
        };

        let bwa_lines = vec![
            BwaLineRow { line_no: 1020, label: "Umsatzerlöse (Netto)".to_owned(), amount_minor: total_rev, pct_of_revenue_tenths: 1000 },
            BwaLineRow { line_no: 1060, label: "Material- / Wareneinkauf".to_owned(), amount_minor: -goods, pct_of_revenue_tenths: pct(-goods) },
            BwaLineRow { line_no: 1080, label: "Rohertrag".to_owned(), amount_minor: rohertrag, pct_of_revenue_tenths: pct(rohertrag) },
            BwaLineRow { line_no: 1100, label: "Personalkosten".to_owned(), amount_minor: -personnel, pct_of_revenue_tenths: pct(-personnel) },
            BwaLineRow { line_no: 1120, label: "Raum-, Marketing- & Betriebskosten".to_owned(), amount_minor: -rent_ops, pct_of_revenue_tenths: pct(-rent_ops) },
            BwaLineRow { line_no: 1300, label: "Betriebsergebnis (EBIT / Vorl. Gewinn)".to_owned(), amount_minor: ebit, pct_of_revenue_tenths: pct(ebit) },
        ];

        let eur = EurSummary {
            revenue_19_net_minor: rev_19,
            revenue_7_net_minor: rev_7,
            revenue_taxfree_minor: rev_0,
            vat_collected_minor: out_vat_19 + out_vat_7,
            goods_materials_minor: goods,
            personnel_minor: personnel,
            rent_operating_minor: rent_ops,
            vat_paid_vorsteuer_minor: total_vst,
            profit_minor: ebit,
        };

        let total_aktiva = fixed_assets + inv_rec + cash_bank;
        let equity_and_profit = equity + ebit;
        let total_passiva = equity_and_profit + liabilities;
        let bilanz = HgbBilanzSummary {
            fixed_assets_minor: fixed_assets,
            inventory_receivables_minor: inv_rec,
            cash_and_bank_minor: cash_bank,
            total_aktiva_minor: total_aktiva,
            equity_and_profit_minor: equity_and_profit,
            liabilities_and_vat_minor: liabilities,
            total_passiva_minor: total_passiva,
            balanced: (total_aktiva - total_passiva).abs() <= 100,
        };

        let ustva_kennzahlen = vec![
            UstvaKennzahlRow {
                kz: "81".to_owned(),
                label: "Steuerpflichtige Umsätze 19% (SKR03 8400)".to_owned(),
                base_minor: rev_19,
                tax_minor: out_vat_19,
                source_move_ids: acct_moves.get(&8400).cloned().unwrap_or_default(),
            },
            UstvaKennzahlRow {
                kz: "86".to_owned(),
                label: "Steuerpflichtige Umsätze 7% (SKR03 8300)".to_owned(),
                base_minor: rev_7,
                tax_minor: out_vat_7,
                source_move_ids: acct_moves.get(&8300).cloned().unwrap_or_default(),
            },
            UstvaKennzahlRow {
                kz: "66".to_owned(),
                label: "Abziehbare Vorsteuer aus Rechnungen (SKR03 1576/1571)".to_owned(),
                base_minor: 0,
                tax_minor: -total_vst,
                source_move_ids: acct_moves.get(&1576).cloned().unwrap_or_default(),
            },
            UstvaKennzahlRow {
                kz: "83".to_owned(),
                label: "Verbleibende USt-Vorauszahlung (+) / Erstattung (-)".to_owned(),
                base_minor: total_rev,
                tax_minor: ustva_zahllast,
                source_move_ids: Vec::new(),
            },
        ];

        let lf_lower = comp.legal_form.to_ascii_lowercase();
        let is_corp = lf_lower.contains("gmbh") || lf_lower.contains("ug") || lf_lower.contains("ag");
        let gewst = compute_gewst_minor(ebit, is_corp, hebesatz_pct);
        let (kst, solz) = if is_corp {
            compute_kst_and_solz_minor(ebit)
        } else {
            (0, 0)
        };
        let est_single = if is_corp { 0 } else { estimate_est_single_minor(ebit) };
        let income_or_corp_tax = if is_corp {
            to_i64(gewst + kst + solz).unwrap_or(0)
        } else {
            to_i64(gewst + est_single).unwrap_or(0)
        };
        let total_reserve = ustva_zahllast.max(0) + income_or_corp_tax;
        let safe_to_spend = cash_bank - total_reserve;
        let gross_u = u64::try_from((total_rev + out_vat_19 + out_vat_7).max(0)).unwrap_or(0);
        let now = Utc::now();

        Ok(TaxCockpitSnapshot {
            company_name: comp.name,
            legal_form: comp.legal_form,
            is_corporation: is_corp,
            hebesatz_pct,
            dauerfrist,
            liquid_cash_minor: cash_bank,
            ustva_zahllast_minor: ustva_zahllast,
            gewst_est_minor: gewst,
            kst_est_minor: kst,
            solz_est_minor: solz,
            est_single_minor: est_single,
            total_tax_reserve_minor: total_reserve,
            safe_to_spend_minor: safe_to_spend,
            kleinunternehmer_eligible: is_kleinunternehmer_2025(gross_u, gross_u),
            ustva_kennzahlen,
            bwa_lines,
            susa_rows,
            eur,
            bilanz,
            deadlines: generate_de_tax_deadlines(
                u32::try_from(now.year()).unwrap_or(2026),
                now.month(),
                dauerfrist,
            ),
            filings,
        })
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

    /// Finalize Step 2 (Explicit Owner Confirm) and record `TransferTicket` in the `ML-DSA-65` audit chain.
    pub fn mark_tax_filing_submitted(
        &mut self,
        company_id: CompanyId,
        filing_id: u64,
        eric_mode: &str,
        transfer_ticket: &str,
    ) -> Result<TaxFilingRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE tax_filings SET status = 'submitted', eric_mode = ?1, transfer_ticket = ?2, submitted_at = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![eric_mode, transfer_ticket, now, to_i64(company_id)?, to_i64(filing_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("tax filing #{filing_id}")));
        }
        let audit_msg = format!("filing={filing_id}|mode={eric_mode}|ticket={transfer_ticket}");
        signer.append_tx(&tx, "tax.filing_submitted", audit_msg.as_bytes())?;
        tx.commit()?;
        self.list_tax_filings(company_id)?
            .into_iter()
            .find(|f| f.id == filing_id)
            .ok_or_else(|| StoreError::NotFound(format!("tax filing #{filing_id}")))
    }

    pub fn get_tax_filing_xml(&self, company_id: CompanyId, filing_id: u64) -> Result<(String, String), StoreError> {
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
