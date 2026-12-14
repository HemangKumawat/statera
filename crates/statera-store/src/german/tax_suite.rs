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
    TaxDeadlineItem, compute_gewst_minor, compute_kst_and_solz_minor,
    estimate_est_single_minor, generate_de_tax_deadlines, is_corporation_legal_form,
    is_kleinunternehmer_2025, ustva_zahllast,
};
use statera_core::ledger::MoveState;

use crate::db::{StateraDb, StoreError, to_i64};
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
        self.compute_tax_cockpit_for_year(company_id, hebesatz_pct, dauerfrist, None)
    }

    pub fn compute_tax_cockpit_for_year(
        &self,
        company_id: CompanyId,
        hebesatz_pct: u64,
        dauerfrist: bool,
        fiscal_year: Option<u32>,
    ) -> Result<TaxCockpitSnapshot, StoreError> {
        let comp = self.get_company(company_id)?;
        let tb = self.trial_balance_for_year(company_id, fiscal_year)?;
        let moves = self.list_journal_moves(company_id)?;
        let filings = self.list_tax_filings(company_id)?;

        // Map account_id -> posted source move IDs for exact provenance drill-down (drafts & other FYs excluded)
        let mut acct_moves: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for m in &moves {
            if m.state != MoveState::Posted {
                continue;
            }
            if let Some(y) = fiscal_year {
                let y64 = u64::from(y);
                let in_ym = (y64 * 100 + 1..=y64 * 100 + 12).contains(&m.period_id);
                let in_ymd = (y64 * 10_000 + 101..=y64 * 10_000 + 1231).contains(&m.period_id);
                if !in_ym && !in_ymd {
                    continue;
                }
            }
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

        let preset_lc = comp.preset.to_ascii_lowercase();
        let is_skr42_or_uni = preset_lc.contains("skr42") || preset_lc.contains("drittmittel") || preset_lc.contains("ngo");
        // Determine SKR04 strictly from declared company preset (never misclassify explicit de_skr03 on 4400 expense!).
        let is_skr04 = is_skr42_or_uni || preset_lc.contains("skr04");

        // Disjoint SKR03 vs SKR04/SKR42/Drittmittel classification — never mixes 4xxx NGO/SKR04 revenue into SKR03 expenses!
        let (rev_19_code, rev_7_code, out_vat_19_code, out_vat_7_code, in_vst_19_code, in_vst_7_code) =
            if is_skr04 {
                (4400_u64, 4300_u64, 3806_u64, 3801_u64, 1406_u64, 1401_u64)
            } else {
                (8400_u64, 8300_u64, 1776_u64, 1771_u64, 1576_u64, 1571_u64)
            };

        let extra_rev19_code: Option<u64> = if preset_lc.contains("skr42") || preset_lc.contains("ngo") {
            Some(4610)
        } else if preset_lc.contains("drittmittel") {
            Some(4130)
        } else {
            None
        };
        let rev_19 = (-by_code.get(&rev_19_code).copied().unwrap_or(0))
            .saturating_add(extra_rev19_code.map_or(0, |c| -by_code.get(&c).copied().unwrap_or(0)));
        let rev_7 = -by_code.get(&rev_7_code).copied().unwrap_or(0);
        let rev_0 = if is_skr42_or_uni || is_skr04 {
            by_code
                .iter()
                .filter(|&(&c, _)| (4000..=4999).contains(&c) && c != rev_19_code && c != rev_7_code && Some(c) != extra_rev19_code)
                .map(|(_, &b)| b.saturating_neg())
                .fold(0_i64, i64::saturating_add)
        } else {
            by_code
                .iter()
                .filter(|&(&c, _)| (8000..=8999).contains(&c) && c != rev_19_code && c != rev_7_code)
                .map(|(_, &b)| b.saturating_neg())
                .fold(0_i64, i64::saturating_add)
        };
        let total_rev = rev_19.saturating_add(rev_7).saturating_add(rev_0);

        let out_vat_19 = -by_code.get(&out_vat_19_code).copied().unwrap_or(0);
        let out_vat_7 = -by_code.get(&out_vat_7_code).copied().unwrap_or(0);
        let in_vorsteuer_19 = by_code.get(&in_vst_19_code).copied().unwrap_or(0);
        let in_vorsteuer_7 = by_code.get(&in_vst_7_code).copied().unwrap_or(0);
        let total_vst = in_vorsteuer_19 + in_vorsteuer_7;
        let ustva_zahllast_val = ustva_zahllast(out_vat_19, out_vat_7, 0, total_vst, 0);

        let mut goods = 0_i64;
        let mut personnel = 0_i64;
        let mut rent_ops = 0_i64;
        let mut fixed_assets = 0_i64;
        let mut inv_rec = 0_i64;
        let mut cash_bank = 0_i64;
        let mut equity = 0_i64;
        let mut liabilities = 0_i64;

        for (&code, &bal) in &by_code {
            if is_skr04 {
                match code {
                    1..=999 => fixed_assets += bal,
                    1000..=1599 | 10000..=69999 => inv_rec += bal,
                    1600..=1999 => cash_bank += bal,
                    2000..=2999 => equity -= bal,
                    3000..=3999 | 70000..=99999 => liabilities -= bal,
                    5000..=5999 => goods += bal,
                    6000..=6199 => personnel += bal,
                    6200..=7999 => rent_ops += bal,
                    _ => {}
                }
            } else {
                match code {
                    1..=599 => fixed_assets += bal,
                    600..=799 | 950..=999 | 1600..=1799 | 70000..=99999 => liabilities -= bal,
                    800..=949 => equity -= bal,
                    1000..=1299 => cash_bank += bal,
                    1300..=1599 | 1800..=1999 | 3960..=3989 | 10000..=69999 => inv_rec += bal,
                    3000..=3959 => goods += bal,
                    2000..=2999 | 4000..=4099 | 4200..=4999 => rent_ops += bal,
                    4100..=4199 => personnel += bal,
                    _ => {}
                }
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
            balanced: total_aktiva == total_passiva,
        };

        let mut vst_moves = acct_moves.get(&in_vst_19_code).cloned().unwrap_or_default();
        if let Some(m7) = acct_moves.get(&in_vst_7_code) {
            for id in m7 {
                if !vst_moves.contains(id) {
                    vst_moves.push(*id);
                }
            }
        }
        let chart_lbl = if is_skr04 { "SKR04" } else { "SKR03" };
        let ustva_kennzahlen = vec![
            UstvaKennzahlRow {
                kz: "81".to_owned(),
                label: format!("Steuerpflichtige Umsätze 19% ({chart_lbl} {rev_19_code})"),
                base_minor: rev_19,
                tax_minor: out_vat_19,
                source_move_ids: acct_moves.get(&rev_19_code).cloned().unwrap_or_default(),
            },
            UstvaKennzahlRow {
                kz: "86".to_owned(),
                label: format!("Steuerpflichtige Umsätze 7% ({chart_lbl} {rev_7_code})"),
                base_minor: rev_7,
                tax_minor: out_vat_7,
                source_move_ids: acct_moves.get(&rev_7_code).cloned().unwrap_or_default(),
            },
            UstvaKennzahlRow {
                kz: "66".to_owned(),
                label: format!(
                    "Abziehbare Vorsteuer aus Rechnungen ({chart_lbl} {in_vst_19_code}/{in_vst_7_code})"
                ),
                base_minor: 0,
                tax_minor: -total_vst,
                source_move_ids: vst_moves,
            },
            UstvaKennzahlRow {
                kz: "83".to_owned(),
                label: "Verbleibende USt-Vorauszahlung (+) / Erstattung (-)".to_owned(),
                base_minor: total_rev,
                tax_minor: ustva_zahllast_val,
                source_move_ids: Vec::new(),
            },
        ];

        let is_corp = is_corporation_legal_form(&comp.legal_form);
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
        let total_reserve = ustva_zahllast_val.max(0) + income_or_corp_tax;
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
            ustva_zahllast_minor: ustva_zahllast_val,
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
}
