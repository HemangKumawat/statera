//! Complete German Tax Filing & Financial Statements Engine (`BWA Form 01`, `SuSa`,
//! `Anlage EÜR` + ELSTER XML, `HGB § 266/§ 275` Bilanz/GuV + `E-Bilanz` XBRL `de-gaap-ci`,
//! `UStVA` Kennzahlen with full Move-ID Provenance, Live Tax Reserve Autopilot, and
//! 2-Step `ML-DSA-65`-Sealed Filing Workflow).

use std::collections::BTreeMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::german_tax::{
    TaxDeadlineItem, compute_gewst_minor, compute_kst_and_solz_minor,
    estimate_est_single_minor_with_rulepack, generate_de_tax_deadlines,
    is_corporation_legal_form, is_kleinunternehmer_with_rulepack, ustva_zahllast,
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
    #[serde(default)]
    pub net_income_minor: i64,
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
        let moves = self.list_standalone_journal_moves(company_id)?;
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
        let is_skr42_or_uni = Self::is_skr42_preset(&preset_lc) || preset_lc.contains("drittmittel");
        // Determine SKR04 strictly from declared company preset (never misclassify explicit de_skr03 on 4400 expense!).
        let is_skr04 = Self::is_skr04_preset(&preset_lc);

        // Disjoint SKR03 vs SKR04/SKR42/Drittmittel classification — never mixes 4xxx NGO/SKR04 revenue into SKR03 expenses!
        let (rev_19_code, rev_7_code, out_vat_19_code, out_vat_7_code, in_vst_19_code, in_vst_7_code) =
            if is_skr04 {
                (4400_u64, 4300_u64, 3806_u64, 3801_u64, 1406_u64, 1401_u64)
            } else {
                (8400_u64, 8300_u64, 1776_u64, 1771_u64, 1576_u64, 1571_u64)
            };

        let extra_rev19_code: Option<u64> = if Self::is_skr42_preset(&preset_lc) {
            Some(4610)
        } else if preset_lc.contains("drittmittel") {
            Some(4130)
        } else {
            None
        };
        let (skonto19_code, skonto7_code) = if is_skr04 { (4736_u64, 4731_u64) } else { (8736_u64, 8731_u64) };
        let skonto_19 = -by_code.get(&skonto19_code).copied().unwrap_or(0);
        let skonto_7 = -by_code.get(&skonto7_code).copied().unwrap_or(0);
        let rev_19 = (-by_code.get(&rev_19_code).copied().unwrap_or(0))
            .saturating_add(extra_rev19_code.map_or(0, |c| -by_code.get(&c).copied().unwrap_or(0)))
            .saturating_add(skonto_19);
        let rev_7 = (-by_code.get(&rev_7_code).copied().unwrap_or(0)).saturating_add(skonto_7);
        let rev_0 = if is_skr42_or_uni || is_skr04 {
            by_code
                .iter()
                .filter(|&(&c, _)| (4000..=4999).contains(&c) && c != rev_19_code && c != rev_7_code && c != skonto19_code && c != skonto7_code && Some(c) != extra_rev19_code)
                .map(|(_, &b)| b.saturating_neg())
                .fold(0_i64, i64::saturating_add)
        } else {
            by_code
                .iter()
                .filter(|&(&c, _)| (8000..=8999).contains(&c) && c != rev_19_code && c != rev_7_code && c != skonto19_code && c != skonto7_code)
                .map(|(_, &b)| b.saturating_neg())
                .fold(0_i64, i64::saturating_add)
        };
        let total_rev = rev_19.saturating_add(rev_7).saturating_add(rev_0);

        let vch_eff = self.chart_accounts(company_id).map_or(if is_skr04 { 3272_u64 } else { 1718_u64 }, |ca| ca.voucher_liability);
        let (rc_out_code, rc_noneu_out_code, rc_noneu_exp_code, rc_in_code, vch_liab, adv_liab, def19, def7, ar_acc) = if is_skr04 {
            (3837_u64, 3835_u64, 5925_u64, 1407_u64, vch_eff, 3250_u64, 3816_u64, 3811_u64, 1200_u64)
        } else {
            (1787_u64, 1785_u64, 3125_u64, 1577_u64, vch_eff, 1710_u64, 1766_u64, 1761_u64, 1400_u64)
        };
        let out_vat_19 = -by_code.get(&out_vat_19_code).copied().unwrap_or(0);
        let out_vat_7 = -by_code.get(&out_vat_7_code).copied().unwrap_or(0);
        let rc_noneu_direct = -by_code.get(&rc_noneu_out_code).copied().unwrap_or(0);
        let rc_out_shared = -by_code.get(&rc_out_code).copied().unwrap_or(0);
        let rc_in_13b = by_code.get(&rc_in_code).copied().unwrap_or(0);
        let in_vorsteuer_19 = by_code.get(&in_vst_19_code).copied().unwrap_or(0);
        let in_vorsteuer_7 = by_code.get(&in_vst_7_code).copied().unwrap_or(0);
        let total_vst = in_vorsteuer_19 + in_vorsteuer_7;
        let ustva_zahllast_val = ustva_zahllast(out_vat_19, out_vat_7, rc_out_shared + rc_noneu_direct, total_vst, rc_in_13b);

        // Align UStVA KZ 81/86 bases with Einzweckgutschein (§ 3 Abs. 14), Down Payments (DP-%), and Cash-Basis (IST-%).
        let (mon_min, mon_max, day_min, day_max) = fiscal_year.map_or((0_i64, i64::MAX, 0_i64, i64::MAX), |y| {
            let y64 = i64::from(y);
            (y64 * 100 + 1, y64 * 100 + 12, y64 * 10_000 + 101, y64 * 10_000 + 1231)
        });
        let sp_adj_yr = |acc: u64, ref_like: &str, vat_acc: Option<u64>| -> Result<i64, StoreError> {
            let rev_like = format!("REV-{ref_like}");
            let double_rev_like = format!("REV-REV-{ref_like}");
            let rev_of_like = format!("REVERSAL OF #%({ref_like}");
            let (d, c): (i64, i64) = if let Some(va) = vat_acc {
                self.conn_ref().query_row(
                    "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
                     FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
                     WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
                       AND (m.reference LIKE ?3 OR m.reference LIKE ?4 OR m.reference LIKE ?5 OR m.reference LIKE ?6)
                       AND ((m.period_id BETWEEN ?7 AND ?8) OR (m.period_id BETWEEN ?9 AND ?10))
                       AND EXISTS (SELECT 1 FROM journal_lines vl WHERE vl.move_id = m.id AND vl.account_id = ?11 AND (vl.credit_minor > 0 OR vl.debit_minor > 0))",
                    params![to_i64(company_id)?, to_i64(acc)?, ref_like, rev_like, double_rev_like, rev_of_like, mon_min, mon_max, day_min, day_max, to_i64(va)?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?
            } else {
                self.conn_ref().query_row(
                    "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
                     FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
                     WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
                       AND (m.reference LIKE ?3 OR m.reference LIKE ?4 OR m.reference LIKE ?5 OR m.reference LIKE ?6)
                       AND ((m.period_id BETWEEN ?7 AND ?8) OR (m.period_id BETWEEN ?9 AND ?10))",
                    params![to_i64(company_id)?, to_i64(acc)?, ref_like, rev_like, double_rev_like, rev_of_like, mon_min, mon_max, day_min, day_max],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?
            };
            Ok(c.saturating_sub(d))
        };
        let ist_pay_net_yr = |vat_acc: u64, def_acc: u64| -> Result<i64, StoreError> {
            let mut ar_s = sp_adj_yr(ar_acc, "IST-PAY-%", Some(vat_acc))?;
            let vat_r = sp_adj_yr(vat_acc, "IST-PAY-%", Some(vat_acc))?;
            if ar_s == 0 { ar_s = sp_adj_yr(ar_acc, "IST-PAY-%", Some(def_acc))?; }
            Ok(ar_s.saturating_sub(vat_r))
        };
        let vch_adj_yr = |vat_acc: u64| -> Result<i64, StoreError> {
            if is_skr04 {
                sp_adj_yr(vch_liab, "VOUCHER-%", Some(vat_acc))
            } else {
                Ok(sp_adj_yr(1718, "VOUCHER-%", Some(vat_acc))?.saturating_add(sp_adj_yr(1796, "VOUCHER-%", Some(vat_acc))?))
            }
        };
        let ustva_kz81_base = rev_19
            .saturating_add(vch_adj_yr(out_vat_19_code)?)
            .saturating_sub(sp_adj_yr(rev_19_code, "REDEEM-SP-%", None)?)
            .saturating_add(sp_adj_yr(adv_liab, "DP-%", Some(out_vat_19_code))?)
            .saturating_sub(sp_adj_yr(rev_19_code, "IST-INV-%", Some(def19))?)
            .saturating_add(ist_pay_net_yr(out_vat_19_code, def19)?);
        let ustva_kz86_base = rev_7
            .saturating_add(vch_adj_yr(out_vat_7_code)?)
            .saturating_sub(sp_adj_yr(rev_7_code, "REDEEM-SP-%", None)?)
            .saturating_add(sp_adj_yr(adv_liab, "DP-%", Some(out_vat_7_code))?)
            .saturating_sub(sp_adj_yr(rev_7_code, "IST-INV-%", Some(def7))?)
            .saturating_add(ist_pay_net_yr(out_vat_7_code, def7)?);

        let (mut goods, mut personnel, mut rent_ops) = (0_i64, 0_i64, 0_i64);
        for (&code, &bal) in &by_code {
            // SKR04, SKR42, and Uni-Drittmittel share SKR04 class numbering (2xxx = Equity, 3xxx = Liabilities, 5xxx..7xxx = Expenses).
            if is_skr42_or_uni || is_skr04 {
                match code {
                    5000..=5999 => goods += bal,
                    6000..=6199 => personnel += bal,
                    6200..=7999 => rent_ops += bal,
                    _ => {}
                }
            } else {
                match code {
                    3000..=3959 => goods += bal,
                    4100..=4199 => personnel += bal,
                    2000..=2999 | 4000..=4099 | 4200..=7999 => rent_ops += bal,
                    _ => {}
                }
            }
        }
        let rohertrag = total_rev - goods;
        let ebit = rohertrag - personnel - rent_ops;
        let pct = |val: i64| -> i64 { if total_rev <= 0 { 0 } else { val.saturating_mul(1000) / total_rev } };
        let bwa_lines = vec![
            BwaLineRow { line_no: 1020, label: "Umsatzerlöse (Netto)".to_owned(), amount_minor: total_rev, pct_of_revenue_tenths: 1000 },
            BwaLineRow { line_no: 1060, label: "Material- / Wareneinkauf".to_owned(), amount_minor: -goods, pct_of_revenue_tenths: pct(-goods) },
            BwaLineRow { line_no: 1080, label: "Rohertrag".to_owned(), amount_minor: rohertrag, pct_of_revenue_tenths: pct(rohertrag) },
            BwaLineRow { line_no: 1100, label: "Personalkosten".to_owned(), amount_minor: -personnel, pct_of_revenue_tenths: pct(-personnel) },
            BwaLineRow { line_no: 1120, label: "Raum-, Marketing- & Betriebskosten".to_owned(), amount_minor: -rent_ops, pct_of_revenue_tenths: pct(-rent_ops) },
            BwaLineRow { line_no: 1300, label: "Betriebsergebnis (EBIT / Vorl. Gewinn)".to_owned(), amount_minor: ebit, pct_of_revenue_tenths: pct(ebit) },
        ];

        // § 4 Abs. 3 EStG EÜR: <VereinnahmteUSt> includes ONLY customer-collected VAT (never § 13b reverse-charge!).
        // § 13b VAT borne by a Kleinunternehmer is already expensed in `rent_ops` (or remitted via 1780/3820), so never double-deduct it here.
        let (vat_prepay_code, vat_prior_code) = if is_skr04 { (3820_u64, 3830_u64) } else { (1780_u64, 1790_u64) };
        let vat_remitted_finanzamt = by_code.get(&vat_prepay_code).copied().unwrap_or(0)
            .saturating_add(by_code.get(&vat_prior_code).copied().unwrap_or(0));
        let eur_vat_collected = out_vat_19 + out_vat_7;
        let eur_vat_outflows = total_vst + vat_remitted_finanzamt;
        let eur_profit = (rev_19 + rev_7 + rev_0 + eur_vat_collected) - (goods + personnel + rent_ops + eur_vat_outflows);
        let eur = EurSummary {
            revenue_19_net_minor: rev_19, revenue_7_net_minor: rev_7, revenue_taxfree_minor: rev_0,
            vat_collected_minor: eur_vat_collected, goods_materials_minor: goods, personnel_minor: personnel,
            rent_operating_minor: rent_ops, vat_paid_vorsteuer_minor: eur_vat_outflows, profit_minor: eur_profit,
        };

        // HGB § 266 instant Balance Sheet (FY{year}_INST = {year}-12-31): strictly cumulative across all prior years!
        let tb_cum = self.trial_balance_up_to_year(company_id, fiscal_year)?;
        let (mut fixed_assets, mut inv_rec, mut cash_bank, mut equity, mut liabilities, mut cum_pnl) = (0_i64, 0_i64, 0_i64, 0_i64, 0_i64, 0_i64);
        for row in &tb_cum {
            let bal = to_i64(row.debit_minor)? - to_i64(row.credit_minor)?;
            let code = row.account_id;
            if is_skr04 {
                match code {
                    1..=999 => fixed_assets += bal,
                    1000..=1599 | 1900..=1999 | 10000..=69999 => inv_rec += bal,
                    1600..=1899 => cash_bank += bal,
                    2000..=2999 => equity -= bal,
                    3000..=3999 | 70000..=99999 => liabilities -= bal,
                    4000..=7999 => cum_pnl -= bal,
                    _ if bal >= 0 => inv_rec += bal,
                    _ => liabilities -= bal,
                }
            } else {
                match code {
                    1..=599 => fixed_assets += bal,
                    600..=799 | 950..=979 | 981..=999 | 1600..=1799 | 70000..=99999 => liabilities -= bal,
                    800..=949 => equity -= bal,
                    1000..=1299 => cash_bank += bal,
                    980 | 1300..=1599 | 1800..=1999 | 3960..=3989 | 10000..=69999 => inv_rec += bal,
                    2000..=3959 | 4000..=8999 => cum_pnl -= bal,
                    _ if bal >= 0 => inv_rec += bal,
                    _ => liabilities -= bal,
                }
            }
        }
        let total_aktiva = fixed_assets + inv_rec + cash_bank;
        let equity_and_profit = equity + cum_pnl;
        let total_passiva = equity_and_profit + liabilities;
        let bilanz = HgbBilanzSummary {
            fixed_assets_minor: fixed_assets, inventory_receivables_minor: inv_rec, cash_and_bank_minor: cash_bank,
            total_aktiva_minor: total_aktiva, equity_and_profit_minor: equity_and_profit,
            liabilities_and_vat_minor: liabilities, total_passiva_minor: total_passiva,
            net_income_minor: ebit, balanced: total_aktiva == total_passiva,
        };

        let mut vst_moves = acct_moves.get(&in_vst_19_code).cloned().unwrap_or_default();
        if let Some(m7) = acct_moves.get(&in_vst_7_code) {
            for id in m7 {
                if !vst_moves.contains(id) {
                    vst_moves.push(*id);
                }
            }
        }
        let chart_lbl = if Self::is_skr42_preset(&preset_lc) {
            "SKR42"
        } else if is_skr04 {
            "SKR04"
        } else {
            "SKR03"
        };
        let mut kz81_moves = acct_moves.get(&rev_19_code).cloned().unwrap_or_default();
        if let Some(extra_c) = extra_rev19_code
            && let Some(extra_m) = acct_moves.get(&extra_c)
        {
            for id in extra_m {
                if !kz81_moves.contains(id) {
                    kz81_moves.push(*id);
                }
            }
        }
        let mut ustva_kennzahlen = vec![
            UstvaKennzahlRow { kz: "81".to_owned(), label: format!("Steuerpflichtige Umsätze 19% ({chart_lbl} {rev_19_code})"), base_minor: ustva_kz81_base, tax_minor: out_vat_19, source_move_ids: kz81_moves },
            UstvaKennzahlRow { kz: "86".to_owned(), label: format!("Steuerpflichtige Umsätze 7% ({chart_lbl} {rev_7_code})"), base_minor: ustva_kz86_base, tax_minor: out_vat_7, source_move_ids: acct_moves.get(&rev_7_code).cloned().unwrap_or_default() },
            UstvaKennzahlRow { kz: "66".to_owned(), label: format!("Abziehbare Vorsteuer aus Rechnungen ({chart_lbl} {in_vst_19_code}/{in_vst_7_code})"), base_minor: 0, tax_minor: -total_vst, source_move_ids: vst_moves },
        ];
        let (ne_d, ne_c): (i64, i64) = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
             WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
               AND ((m.period_id BETWEEN ?3 AND ?4) OR (m.period_id BETWEEN ?5 AND ?6))
               AND EXISTS (SELECT 1 FROM journal_lines el WHERE el.move_id = m.id AND el.account_id = ?7)",
            params![to_i64(company_id)?, to_i64(rc_out_code)?, mon_min, mon_max, day_min, day_max, to_i64(rc_noneu_exp_code)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let rc_noneu_from_shared = ne_c - ne_d;
        let rc_noneu_13b = rc_noneu_direct + rc_noneu_from_shared;
        let rc_eu_13b = rc_out_shared - rc_noneu_from_shared;
        if rc_eu_13b != 0 || rc_noneu_13b != 0 || rc_in_13b != 0 {
            let rc_base = |v: i64| if v >= 0 { (v * 100 + 9) / 19 } else { (v * 100 - 9) / 19 };
            if rc_eu_13b != 0 {
                ustva_kennzahlen.push(UstvaKennzahlRow { kz: "46/47".to_owned(), label: format!("EU-Leistungen § 13b Abs. 1 UStG ({chart_lbl} {rc_out_code})"), base_minor: rc_base(rc_eu_13b), tax_minor: rc_eu_13b, source_move_ids: acct_moves.get(&rc_out_code).cloned().unwrap_or_default() });
            }
            if rc_noneu_13b != 0 {
                ustva_kennzahlen.push(UstvaKennzahlRow { kz: "84/85".to_owned(), label: format!("Drittland-Leistungen § 13b Abs. 2 Nr. 1 UStG ({chart_lbl} {rc_noneu_out_code}/{rc_noneu_exp_code})"), base_minor: rc_base(rc_noneu_13b), tax_minor: rc_noneu_13b, source_move_ids: acct_moves.get(&rc_noneu_out_code).or_else(|| acct_moves.get(&rc_noneu_exp_code)).cloned().unwrap_or_default() });
            }
            ustva_kennzahlen.push(UstvaKennzahlRow { kz: "67".to_owned(), label: format!("Vorsteuer aus § 13b UStG ({chart_lbl} {rc_in_code})"), base_minor: 0, tax_minor: -rc_in_13b, source_move_ids: acct_moves.get(&rc_in_code).cloned().unwrap_or_default() });
        }
        ustva_kennzahlen.push(UstvaKennzahlRow { kz: "83".to_owned(), label: "Verbleibende USt-Vorauszahlung (+) / Erstattung (-)".to_owned(), base_minor: total_rev, tax_minor: ustva_zahllast_val, source_move_ids: Vec::new() });

        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let cur_year = today.get(0..4).and_then(|s| s.parse::<i32>().ok()).unwrap_or(2026);
        let cur_month = today.get(5..7).and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
        let ytd_year = fiscal_year.map_or(cur_year, |y| i32::try_from(y).unwrap_or(cur_year));
        let est_date = format!("{ytd_year}-12-18");
        let is_corp = is_corporation_legal_form(&comp.legal_form);
        let gewst = compute_gewst_minor(ebit, is_corp, hebesatz_pct);
        let (kst, solz) = if is_corp { compute_kst_and_solz_minor(ebit) } else { (0, 0) };
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let est_raw = if is_corp { 0 } else { estimate_est_single_minor_with_rulepack(&rp, ebit, &est_date) };
        let est_credit_35 = if is_corp { 0 } else { statera_core::german_tax::compute_est_gewst_credit_35_minor(ebit, gewst, est_raw) };
        let est_single = est_raw.saturating_sub(est_credit_35);
        let income_or_corp_tax = to_i64(if is_corp { gewst + kst + solz } else { gewst + est_single }).unwrap_or(0);
        let total_reserve = ustva_zahllast_val.max(0) + income_or_corp_tax;
        let safe_to_spend = cash_bank - total_reserve;
        let lp = self.get_company_legal_profile(company_id)?;
        let ytd_dash = format!("{ytd_year}-");
        let ytd_rev = self.posted_revenue_berlin_ytd(company_id, &ytd_dash, None)?;
        let open_pos_net = self.open_pos_revenue_berlin_ytd(company_id, &ytd_dash, None)?;
        let ytd_u = ytd_rev.saturating_add(open_pos_net);

        Ok(TaxCockpitSnapshot {
            company_name: comp.name, legal_form: comp.legal_form, is_corporation: is_corp, hebesatz_pct, dauerfrist,
            liquid_cash_minor: cash_bank, ustva_zahllast_minor: ustva_zahllast_val, gewst_est_minor: gewst,
            kst_est_minor: kst, solz_est_minor: solz, est_single_minor: est_single, total_tax_reserve_minor: total_reserve,
            safe_to_spend_minor: safe_to_spend, kleinunternehmer_eligible: is_kleinunternehmer_with_rulepack(&rp, lp.prior_year_turnover_minor, ytd_u),
            ustva_kennzahlen, bwa_lines, susa_rows, eur, bilanz,
            deadlines: generate_de_tax_deadlines(u32::try_from(cur_year).unwrap_or(2026), cur_month, dauerfrist),
            filings,
        })
    }
}
