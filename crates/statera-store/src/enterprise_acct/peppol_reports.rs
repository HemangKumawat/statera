//! Wave 3.1 Fiscal Standards & Periodic Operations (`O1–O3`):
//! - 3-level Dunning (`Mahnung 1/2/3`), ARAP/PRAP deferrals (exact last-period remainder),
//!   Multi-step Approvals, Promotions/Coupons
//! - **PEPPOL BIS Billing 3.0** UBL 2.1 XML generator (`EN16931`)
//! - EU OSS + Ring-2 Intrastat dispatch report + Declarative BWA/GuV/Bilanz Report Engine.

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::reconcile::straight_line_schedule;
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

pub use super::peppol_xml::{PeppolInvoiceInput, build_peppol_bis3_ubl, validate_peppol_bis3_rules};
use super::peppol_xml::fmt_eur;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeferralRunResult { pub ref_code: String, pub kind: String, pub slices_minor: Vec<MinorUnits>, pub move_ids: Vec<u64> }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalState { pub doc_type: String, pub doc_ref: String, pub required_steps: u64, pub current_step: u64, pub status: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportLine { pub section: String, pub label: String, pub balance_minor: i64 }

fn advance_yyyymm(period_id: u64, months: usize) -> u64 {
    let ym = if period_id >= 10_000_000 { period_id / 100 } else { period_id };
    let y = ym / 100;
    let m0 = (ym % 100).saturating_sub(1).saturating_add(u64::try_from(months).unwrap_or(0));
    (y + m0 / 12) * 100 + (m0 % 12) + 1
}

/// Build a Ring-2 German Destatis Intrastat CSV dispatch report.
pub fn build_intrastat_csv(period_yyyymm: &str, rows: &[(&str, &str, u64, MinorUnits)]) -> String {
    let mut out = String::from("period;partner_eu_country;cn8_code;net_mass_kg;invoice_value_eur\n");
    for &(country, cn8, kg, val) in rows {
        use std::fmt::Write as _;
        let _ = writeln!(out, "{period_yyyymm};{country};{cn8};{kg};{}", fmt_eur(val));
    }
    out
}

impl StateraDb {
    /// Post 3-level German Dunning (`Mahnung 1/2/3`) with optional chart-aware balanced reminder fee.
    pub fn post_dunning_level(
        &mut self,
        company_id: CompanyId,
        invoice_ref: &str,
        level: u64,
        fee_minor: MinorUnits,
    ) -> Result<Option<u64>, StoreError> {
        if !(1..=3).contains(&level) {
            return Err(StoreError::Conflict("dunning level must be 1, 2, or 3".to_owned()));
        }
        let move_id = if fee_minor > 0 {
            let ca = self.chart_accounts(company_id)?;
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Mahngebuehren', 'Mahngebuehren', 'revenue')",
                params![to_i64(company_id)?, to_i64(ca.dunning_income)?],
            )?;
            Some(
                self.post_journal_move(&(format!("DUN-L{level}-{invoice_ref}")), &JournalMove {
                    id: 0,
                    company_id,
                    period_id: current_period_id(),
                    state: MoveState::Draft,
                    reference: format!("DUN-L{level}-{invoice_ref}"),
                    lines: vec![
                        JournalLine { company_id, account_id: ca.ar, debit: fee_minor, credit: 0, label: format!("Mahnung {level} fee {invoice_ref}") },
                        JournalLine { company_id, account_id: ca.dunning_income, debit: 0, credit: fee_minor, label: format!("Mahngebuehr {invoice_ref}") },
                    ],
                })?
                .move_id
                .unwrap_or(0),
            )
        } else {
            None
        };
        self.conn.execute(
            "INSERT OR IGNORE INTO dunning_events (company_id, invoice_ref, level, fee_minor, move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                invoice_ref,
                to_i64(level)?,
                to_i64(fee_minor)?,
                move_id.map(to_i64).transpose()?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(move_id)
    }

    /// Create and post all periods of a chart-aware ARAP/PRAP deferral schedule advancing monthly `YYYYMM`.
    pub fn post_deferral_schedule(
        &mut self,
        company_id: CompanyId,
        ref_code: &str,
        kind: &str,
        total_minor: MinorUnits,
        periods: usize,
        target_account_id: u64,
    ) -> Result<DeferralRunResult, StoreError> {
        let ca = self.chart_accounts(company_id)?;
        let source_acct = match kind {
            "arap" => ca.arap,
            "prap" => ca.prap,
            _ => return Err(StoreError::Conflict("deferral kind must be arap or prap".to_owned())),
        };
        if total_minor == 0 || periods == 0 || periods > 1200 {
            return Err(StoreError::Integrity(format!("deferral requires total_minor > 0 and periods in 1..=1200 (got total={total_minor}, periods={periods})")));
        }
        self.run_atomic_tx("post_deferral_schedule", |db| {
            db.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
                params![
                    to_i64(company_id)?,
                    to_i64(source_acct)?,
                    if kind == "arap" { "Aktive Rechnungsabgrenzung (ARAP)" } else { "Passive Rechnungsabgrenzung (PRAP)" },
                    if kind == "arap" { "asset" } else { "liability" }
                ],
            )?;
            let slices = straight_line_schedule(total_minor, u64::try_from(periods).unwrap_or(0));
            let mut move_ids = Vec::with_capacity(slices.len());
            let start_period = current_period_id();
            for (idx, &amt) in slices.iter().enumerate() {
                if amt == 0 { continue; }
                let slice_period = advance_yyyymm(start_period, idx);
                let lines = if kind == "arap" {
                    vec![
                        JournalLine { company_id, account_id: target_account_id, debit: amt, credit: 0, label: format!("ARAP release {} #{}", ref_code, idx + 1) },
                        JournalLine { company_id, account_id: source_acct, debit: 0, credit: amt, label: format!("ARAP credit {} #{}", ref_code, idx + 1) },
                    ]
                } else {
                    vec![
                        JournalLine { company_id, account_id: source_acct, debit: amt, credit: 0, label: format!("PRAP release {} #{}", ref_code, idx + 1) },
                        JournalLine { company_id, account_id: target_account_id, debit: 0, credit: amt, label: format!("PRAP revenue {} #{}", ref_code, idx + 1) },
                    ]
                };
                let mv = db.post_journal_move(&format!("DEF-{}-{}-{}", kind.to_uppercase(), ref_code, idx + 1), &JournalMove {
                    id: 0, company_id, period_id: slice_period, state: MoveState::Draft,
                    reference: format!("DEF-{}-{}-{}", kind.to_uppercase(), ref_code, idx + 1), lines,
                })?;
                move_ids.push(mv.move_id.unwrap_or(0));
            }
            db.conn_ref().execute(
                "INSERT INTO deferral_schedules
                    (company_id, ref_code, kind, total_minor, periods, posted_periods, source_account_id, target_account_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?8)
                 ON CONFLICT(company_id, ref_code) DO UPDATE SET posted_periods = excluded.posted_periods",
                params![
                    to_i64(company_id)?, ref_code, kind, to_i64(total_minor)?,
                    to_i64(u64::try_from(periods).unwrap_or(0))?, to_i64(source_acct)?,
                    to_i64(target_account_id)?, Utc::now().to_rfc3339(),
                ],
            )?;
            Ok(DeferralRunResult { ref_code: ref_code.to_owned(), kind: kind.to_owned(), slices_minor: slices, move_ids })
        })
    }

    /// Create or advance a multi-step approval chain (`doc_type`, `doc_ref`, `required_steps`).
    pub fn advance_approval_chain(
        &self,
        company_id: CompanyId,
        doc_type: &str,
        doc_ref: &str,
        required_steps: u64,
        approver_email: &str,
    ) -> Result<ApprovalState, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT OR IGNORE INTO approval_chains
                (company_id, doc_type, doc_ref, required_steps, current_step, status, approvers_json, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, 'pending', '[]', ?5)",
            params![to_i64(company_id)?, doc_type, doc_ref, to_i64(required_steps.max(1))?, now],
        )?;
        let (req, cur, raw_json): (i64, i64, String) = self.conn.query_row(
            "SELECT required_steps, current_step, approvers_json FROM approval_chains
             WHERE company_id = ?1 AND doc_type = ?2 AND doc_ref = ?3",
            params![to_i64(company_id)?, doc_type, doc_ref],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut approvers: Vec<String> = serde_json::from_str(&raw_json).unwrap_or_default();
        let req_u = to_u64(req)?;
        let mut cur_u = to_u64(cur)?;
        if !approvers.iter().any(|a| a == approver_email) && cur_u < req_u {
            approvers.push(approver_email.to_owned());
            cur_u += 1;
        }
        let status = if cur_u >= req_u { "approved" } else { "pending" };
        self.conn.execute(
            "UPDATE approval_chains SET current_step = ?1, status = ?2, approvers_json = ?3
             WHERE company_id = ?4 AND doc_type = ?5 AND doc_ref = ?6",
            params![
                to_i64(cur_u)?,
                status,
                serde_json::to_string(&approvers).unwrap_or_else(|_| "[]".to_owned()),
                to_i64(company_id)?,
                doc_type,
                doc_ref,
            ],
        )?;
        Ok(ApprovalState {
            doc_type: doc_type.to_owned(),
            doc_ref: doc_ref.to_owned(),
            required_steps: req_u,
            current_step: cur_u,
            status: status.to_owned(),
        })
    }

    /// Create/evaluate a coupon/promotion code against an order total.
    pub fn upsert_and_apply_promotion(
        &self,
        company_id: CompanyId,
        code: &str,
        discount_bps: u64,
        flat_minor: MinorUnits,
        order_gross_minor: MinorUnits,
    ) -> Result<MinorUnits, StoreError> {
        self.conn.execute(
            "INSERT INTO promotions (company_id, code, discount_bps, flat_minor, min_order_minor, active, uses_count, max_uses, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, 1, 0, 0, ?5)
             ON CONFLICT(company_id, code) DO UPDATE SET discount_bps = excluded.discount_bps, flat_minor = excluded.flat_minor",
            params![to_i64(company_id)?, code, to_i64(discount_bps)?, to_i64(flat_minor)?, Utc::now().to_rfc3339()],
        )?;
        let pct_disc = u64::try_from((u128::from(order_gross_minor) * u128::from(discount_bps)) / 10_000).unwrap_or(0);
        let total_disc = pct_disc.saturating_add(flat_minor).min(order_gross_minor);
        self.conn.execute(
            "UPDATE promotions SET uses_count = uses_count + 1 WHERE company_id = ?1 AND code = ?2",
            params![to_i64(company_id)?, code],
        )?;
        Ok(total_disc)
    }

    /// Declarative BWA / `GuV` / Bilanz financial report engine summing live posted `journal_lines` (chart-aware `SKR03`/`SKR04`/`SKR42`).
    pub fn run_declarative_report(&self, company_id: CompanyId, report_kind: &str) -> Result<Vec<ReportLine>, StoreError> {
        let is_skr04 = self.company_is_skr04(company_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT l.account_id, COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             WHERE m.company_id = ?1 AND m.state = 'posted'
               AND COALESCE(m.source_model, '') != 'hgb_consolidation'
             GROUP BY l.account_id",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        let (mut assets, mut liab_eq, mut rev, mut exp) = (0_i64, 0_i64, 0_i64, 0_i64);
        for row in rows {
            let (acct, deb, cred) = row?;
            if is_skr04 {
                match acct {
                    1..=1999 | 10000..=69999 => assets = assets.saturating_add(deb - cred),
                    2000..=3999 | 70000..=99999 => liab_eq = liab_eq.saturating_add(cred - deb),
                    4000..=4999 => rev = rev.saturating_add(cred - deb),
                    5000..=7999 => exp = exp.saturating_add(deb - cred),
                    _ => {}
                }
            } else {
                match acct {
                    1..=599 | 980 | 1000..=1599 | 1800..=1999 | 3960..=3989 | 10000..=69999 => assets = assets.saturating_add(deb - cred),
                    600..=979 | 981..=999 | 1600..=1799 | 70000..=99999 => liab_eq = liab_eq.saturating_add(cred - deb),
                    2600..=2799 | 8000..=8999 => rev = rev.saturating_add(cred - deb),
                    _ => exp = exp.saturating_add(deb - cred),
                }
            }
        }
        let rev_label = if is_skr04 { "Gesamtleistung (SKR04/42 4xxx)" } else { "Gesamtleistung (SKR03 8xxx)" };
        Ok(match report_kind {
            "bilanz" => vec![
                ReportLine { section: "Aktiva".to_owned(), label: "Vermoegensgegenstaende & Bank".to_owned(), balance_minor: assets },
                ReportLine { section: "Passiva".to_owned(), label: "Verbindlichkeiten & Eigenkapital".to_owned(), balance_minor: liab_eq },
                ReportLine { section: "Ergebnis".to_owned(), label: "Jahresueberschuss / -fehlbetrag".to_owned(), balance_minor: rev - exp },
            ],
            _ => vec![
                ReportLine { section: "Umsatzerloese".to_owned(), label: rev_label.to_owned(), balance_minor: rev },
                ReportLine { section: "Aufwendungen".to_owned(), label: "Wareneinsatz & Betriebskosten".to_owned(), balance_minor: exp },
                ReportLine { section: "Betriebsergebnis".to_owned(), label: "EBITDA / Vorlaeufiges Ergebnis".to_owned(), balance_minor: rev - exp },
            ],
        })
    }
}
