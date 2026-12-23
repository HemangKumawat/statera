//! Wave 3.1 Enterprise Accounting & Fiscal Modules (`O1–O3`):
//! - Controlled-subsidiary Group Consolidation + HGB § 290/§ 311 Intercompany Eliminations
//! - Cash-Basis (`Ist`) VAT (`§ 20 UStG`) deferred suspense + payment-triggered release
//! - Unrealized FX Revaluation + period-open reversal + CTA balance
//! - Bank Reconciliation Models (`Skonto` / tolerance auto-writeoff)
//! - Down Payments & Payment Terms, Budgets, Multi-Step Approvals, 3-Level Dunning,
//!   ARAP/PRAP Deferrals, Declining-Balance `AfA`, and Promotions/Coupons.

pub mod peppol_reports;
pub mod peppol_xml;
pub mod reconcile_budgets;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::enterprise_math::{
    CashBasisInvoice, EliminationDecision, EntityRelation,
    cash_basis_deferred_remaining, classify_hgb_relation, compute_fx_reval_entry,
    convert_fx_minor, evaluate_intercompany_elimination, release_vat_on_payment,
    reverse_fx_reval_entry,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsolidationLinkRow {
    pub id: u64,
    pub parent_company_id: CompanyId,
    pub child_company_id: CompanyId,
    pub voting_share_bps: u64,
    pub has_control_agreement: bool,
    pub hgb_relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EliminationResult {
    pub group_run_ref: String,
    pub seller_company_id: CompanyId,
    pub buyer_company_id: CompanyId,
    pub amount_minor: MinorUnits,
    pub status: String,
    pub eliminated_minor: MinorUnits,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashBasisStatus {
    pub id: u64,
    pub invoice_ref: String,
    pub invoice_move_id: u64,
    pub gross_minor: MinorUnits,
    pub total_vat_minor: MinorUnits,
    pub paid_minor: MinorUnits,
    pub released_vat_minor: MinorUnits,
    pub deferred_remaining_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxRevalResult {
    pub ref_code: String,
    pub home_booked_minor: MinorUnits,
    pub home_closing_minor: MinorUnits,
    pub reval_move_id: Option<u64>,
    pub reversed_move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetVarianceRow {
    pub account_id: u64,
    pub planned_minor: MinorUnits,
    pub actual_minor: i64,
    pub variance_minor: i64,
}

impl StateraDb {
    pub(super) fn ensure_phase3_account(&self, company_id: CompanyId, account_id: u64, name: &str, kind: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
            params![to_i64(company_id)?, to_i64(account_id)?, name, kind],
        )?;
        Ok(())
    }

    /// Register a parent→child ownership link classified under HGB § 290 vs § 311.
    pub fn upsert_consolidation_link(
        &self,
        parent_company_id: CompanyId,
        child_company_id: CompanyId,
        voting_share_bps: u64,
        has_control_agreement: bool,
    ) -> Result<ConsolidationLinkRow, StoreError> {
        let rel = classify_hgb_relation(parent_company_id == child_company_id, voting_share_bps, has_control_agreement);
        let rel_str = match rel {
            EntityRelation::Parent => "parent",
            EntityRelation::ControlledSubsidiary => "controlled_subsidiary",
            EntityRelation::AssociateEquityOnly => "associate_equity_only",
            EntityRelation::Unrelated => "unrelated",
        };
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO entity_consolidation_links
                (parent_company_id, child_company_id, voting_share_bps, has_control_agreement, hgb_relation, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(parent_company_id, child_company_id) DO UPDATE SET
                voting_share_bps = excluded.voting_share_bps,
                has_control_agreement = excluded.has_control_agreement,
                hgb_relation = excluded.hgb_relation",
            params![
                to_i64(parent_company_id)?,
                to_i64(child_company_id)?,
                to_i64(voting_share_bps)?,
                i64::from(has_control_agreement),
                rel_str,
                now,
            ],
        )?;
        if parent_company_id != child_company_id {
            let sync_mode = match rel {
                EntityRelation::ControlledSubsidiary | EntityRelation::Parent => "controlled_full",
                EntityRelation::AssociateEquityOnly | EntityRelation::Unrelated => "equity_excluded",
            };
            let own_i = to_i64(voting_share_bps.min(10_000))?;
            self.conn.execute(
                "UPDATE companies SET consolidation_mode = ?2, ownership_bps = ?3 WHERE id = ?1",
                params![to_i64(child_company_id)?, sync_mode, own_i],
            )?;
        }
        let id: i64 = self.conn.query_row(
            "SELECT id FROM entity_consolidation_links WHERE parent_company_id = ?1 AND child_company_id = ?2",
            params![to_i64(parent_company_id)?, to_i64(child_company_id)?],
            |r| r.get(0),
        )?;
        Ok(ConsolidationLinkRow {
            id: to_u64(id)?,
            parent_company_id,
            child_company_id,
            voting_share_bps,
            has_control_agreement,
            hgb_relation: rel_str.to_owned(),
        })
    }

    /// Resolve HGB § 290 full-consolidation company IDs, honoring explicit `entity_consolidation_links`
    /// (including `Beherrschungsvertrag` control agreements and § 311 associate overrides) over legacy `companies` columns.
    pub(crate) fn controlled_company_ids_with_links(&self) -> Result<Vec<CompanyId>, StoreError> {
        let companies = self.list_companies()?;
        let mode_by_id: std::collections::HashMap<CompanyId, (statera_core::security::ConsolidationMode, u32)> = companies
            .iter()
            .map(|c| (c.id, (c.consolidation_mode, c.ownership_bps)))
            .collect();
        let mut stmt = self.conn.prepare(
            "SELECT parent_company_id, child_company_id, voting_share_bps, has_control_agreement
             FROM entity_consolidation_links WHERE parent_company_id != child_company_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        let mut links_by_child: std::collections::HashMap<CompanyId, Vec<(CompanyId, u64, bool)>> =
            std::collections::HashMap::new();
        for row in rows {
            let (pid, cid, bps, ctrl) = row?;
            links_by_child.entry(to_u64(cid)?).or_default().push((to_u64(pid)?, to_u64(bps)?, ctrl != 0));
        }
        let mut out = Vec::new();
        for c in companies {
            let included = if let Some(links) = links_by_child.get(&c.id) {
                links.iter().any(|&(pid, bps, ctrl)| {
                    let parent_ok = mode_by_id.get(&pid).is_some_and(|(pm, _)| {
                        matches!(pm, statera_core::security::ConsolidationMode::ControlledFull)
                    });
                    parent_ok && classify_hgb_relation(false, bps, ctrl) == EntityRelation::ControlledSubsidiary
                })
            } else {
                c.consolidation_mode.included_in_full_consolidation(c.ownership_bps)
            };
            if included {
                out.push(c.id);
            }
        }
        Ok(out)
    }

    fn resolve_hgb_relation(&self, parent_id: CompanyId, entity_id: CompanyId) -> Result<EntityRelation, StoreError> {
        if parent_id == entity_id {
            return Ok(EntityRelation::Parent);
        }
        let row: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT voting_share_bps, has_control_agreement FROM entity_consolidation_links
                 WHERE parent_company_id = ?1 AND child_company_id = ?2",
                params![to_i64(parent_id)?, to_i64(entity_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((bps, ctrl)) => classify_hgb_relation(false, to_u64(bps)?, ctrl != 0),
            None => EntityRelation::Unrelated,
        })
    }

    /// Evaluate and post an HGB § 290/§ 311 intercompany elimination.
    /// Controlled pairs eliminate to `€0.00` net; 29% associates are strictly excluded.
    pub fn post_intercompany_elimination(
        &mut self,
        group_run_ref: &str,
        parent_company_id: CompanyId,
        seller_company_id: CompanyId,
        buyer_company_id: CompanyId,
        amount_minor: MinorUnits,
    ) -> Result<EliminationResult, StoreError> {
        let seller_rel = self.resolve_hgb_relation(parent_company_id, seller_company_id)?;
        let buyer_rel = self.resolve_hgb_relation(parent_company_id, buyer_company_id)?;
        let decision = evaluate_intercompany_elimination(seller_rel, buyer_rel, amount_minor);
        let now = Utc::now().to_rfc3339();
        match decision {
            EliminationDecision::EliminateFull(elim) => self.run_atomic_tx("ic_elim", |db| {
                let ca = db.chart_accounts(parent_company_id)?;
                db.ensure_phase3_account(parent_company_id, ca.ic_rev_elim, "IC Konsolidierung Erloese", "revenue")?;
                db.ensure_phase3_account(parent_company_id, ca.ic_exp_elim, "IC Konsolidierung Aufwand", "expense")?;
                let period = current_period_id();
                let mv = db.post_journal_move_with_source(&format!("IC-ELIM-{group_run_ref}-{seller_company_id}-{buyer_company_id}"), &JournalMove {
                    id: 0, company_id: parent_company_id, period_id: period, state: MoveState::Draft,
                    reference: format!("IC-ELIM-{group_run_ref}-{seller_company_id}-{buyer_company_id}"),
                    lines: vec![
                        JournalLine { company_id: parent_company_id, account_id: ca.ic_rev_elim, debit: elim, credit: 0, label: format!("IC revenue elimination {seller_company_id}->{buyer_company_id}") },
                        JournalLine { company_id: parent_company_id, account_id: ca.ic_exp_elim, debit: 0, credit: elim, label: format!("IC expense elimination {seller_company_id}->{buyer_company_id}") },
                    ],
                }, Some("hgb_consolidation"), None)?;
                db.conn.execute(
                    "INSERT INTO intercompany_eliminations
                        (group_run_ref, parent_company_id, seller_company_id, buyer_company_id, amount_minor, status, move_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'eliminated', ?6, ?7)",
                    params![group_run_ref, to_i64(parent_company_id)?, to_i64(seller_company_id)?, to_i64(buyer_company_id)?, to_i64(elim)?, to_i64(mv.move_id.unwrap_or(0))?, now],
                )?;
                Ok(EliminationResult {
                    group_run_ref: group_run_ref.to_owned(), seller_company_id, buyer_company_id,
                    amount_minor, status: "eliminated".to_owned(), eliminated_minor: elim,
                    move_id: Some(mv.move_id.unwrap_or(0)),
                })
            }),
            EliminationDecision::ExcludedNotControlled => {
                self.conn.execute(
                    "INSERT INTO intercompany_eliminations
                        (group_run_ref, parent_company_id, seller_company_id, buyer_company_id, amount_minor, status, move_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'excluded_hgb311_associate', NULL, ?6)",
                    params![
                        group_run_ref,
                        to_i64(parent_company_id)?,
                        to_i64(seller_company_id)?,
                        to_i64(buyer_company_id)?,
                        to_i64(amount_minor)?,
                        now,
                    ],
                )?;
                Ok(EliminationResult {
                    group_run_ref: group_run_ref.to_owned(),
                    seller_company_id,
                    buyer_company_id,
                    amount_minor,
                    status: "excluded_hgb311_associate".to_owned(),
                    eliminated_minor: 0,
                    move_id: None,
                })
            }
            EliminationDecision::RejectedZeroAmount => Err(StoreError::Conflict(
                "intercompany elimination amount must be > 0".to_owned(),
            )),
        }
    }

    /// Post a German Cash-Basis (`Ist-Versteuerung`, § 20 `UStG`) customer invoice parking VAT in `1766`/`1761`.
    pub fn post_cash_basis_invoice(
        &mut self,
        company_id: CompanyId,
        invoice_ref: &str,
        net_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<CashBasisStatus, StoreError> {
        if !matches!(vat_rate_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!("Unsupported German VAT rate {vat_rate_bps} bps (allowed: 0, 700, 1900)")));
        }
        self.run_atomic_tx("cash_basis_invoice", |db| {
            let comp = db.get_company(company_id)?;
            if comp.vat_id.trim().is_empty() && comp.steuernummer.trim().is_empty() {
                return Err(StoreError::Integrity(
                    "German § 14 Abs. 4 Nr. 2 UStG requires company USt-IdNr. (BT-31) or Steuernummer (BT-32) before posting a cash-basis invoice".to_owned(),
                ));
            }
            let is_ku = db.check_kleinunternehmer_for_sale(company_id, net_minor)?;
            let eff_vat_bps = if is_ku { 0 } else { vat_rate_bps };
            let ca = db.chart_accounts(company_id)?;
            let vat_minor = u64::try_from((u128::from(net_minor) * u128::from(eff_vat_bps) + 5_000) / 10_000).unwrap_or(0);
            let gross_minor = net_minor.saturating_add(vat_minor);
            let deferred_acct = if eff_vat_bps == 700 { ca.deferred_vat7 } else { ca.deferred_vat19 };
            db.ensure_phase3_account(company_id, deferred_acct, "USt nicht faellig (Ist-Versteuerung)", "liability")?;
            let rev_acct = match eff_vat_bps { 700 => ca.rev7, 0 => ca.rev0, _ => ca.rev19 };
            let mut lines = vec![
                JournalLine { company_id, account_id: ca.ar, debit: gross_minor, credit: 0, label: format!("AR {invoice_ref}") },
                JournalLine { company_id, account_id: rev_acct, debit: 0, credit: net_minor, label: if is_ku { format!("Revenue § 19 UStG {invoice_ref}") } else { format!("Revenue {invoice_ref}") } },
            ];
            if vat_minor > 0 {
                lines.push(JournalLine { company_id, account_id: deferred_acct, debit: 0, credit: vat_minor, label: format!("Deferred Ist VAT {invoice_ref}") });
            }
            let mv = db.post_journal_move(&format!("IST-INV-{invoice_ref}"), &JournalMove {
                id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                reference: format!("IST-INV-{invoice_ref}"), lines,
            })?;
            let now = Utc::now().to_rfc3339();
            db.conn.execute(
                "INSERT INTO cash_basis_vat_invoices (company_id, invoice_ref, invoice_move_id, vat_rate_bps, gross_minor, total_vat_minor, paid_minor, released_vat_minor, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, ?7)",
                params![to_i64(company_id)?, invoice_ref, to_i64(mv.move_id.unwrap_or(0))?, to_i64(eff_vat_bps)?, to_i64(gross_minor)?, to_i64(vat_minor)?, now],
            )?;
            let id = to_u64(db.conn.last_insert_rowid())?;
            Ok(CashBasisStatus {
                id, invoice_ref: invoice_ref.to_owned(), invoice_move_id: mv.move_id.unwrap_or(0),
                gross_minor, total_vat_minor: vat_minor, paid_minor: 0, released_vat_minor: 0, deferred_remaining_minor: vat_minor,
            })
        })
    }

    /// Record cash receipt against a Cash-Basis (`Ist`) invoice, releasing exact proportional VAT atomically.
    pub fn record_cash_basis_payment(
        &mut self,
        company_id: CompanyId,
        invoice_ref: &str,
        payment_minor: MinorUnits,
    ) -> Result<(CashBasisStatus, MinorUnits, u64), StoreError> {
        self.run_atomic_tx("cash_basis_payment", |db| {
            let (id, inv_move_id, rate_bps, gross, total_vat, paid, released): (i64, i64, i64, i64, i64, i64, i64) =
                db.conn.query_row(
                    "SELECT id, invoice_move_id, vat_rate_bps, gross_minor, total_vat_minor, paid_minor, released_vat_minor
                     FROM cash_basis_vat_invoices WHERE company_id = ?1 AND invoice_ref = ?2",
                    params![to_i64(company_id)?, invoice_ref],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                )?;
            let inv = CashBasisInvoice {
                gross_minor: to_u64(gross)?, total_vat_minor: to_u64(total_vat)?,
                paid_so_far_minor: to_u64(paid)?, released_vat_minor: to_u64(released)?,
            };
            let remaining = inv.gross_minor.saturating_sub(inv.paid_so_far_minor);
            let applied_pay = payment_minor.min(remaining);
            if applied_pay == 0 {
                return Err(StoreError::Conflict(format!("cash-basis invoice {invoice_ref} is already fully paid or payment is zero")));
            }
            let (next, vat_delta) = release_vat_on_payment(inv, applied_pay);
            let rate = to_u64(rate_bps)?;
            let ca = db.chart_accounts(company_id)?;
            let def_acct = if rate == 700 { ca.deferred_vat7 } else { ca.deferred_vat19 };
            let due_acct = if rate == 700 { ca.output_vat7 } else { ca.output_vat19 };
            db.ensure_phase3_account(company_id, def_acct, "USt nicht faellig (Ist)", "liability")?;
            db.ensure_phase3_account(company_id, due_acct, "USt faellig", "liability")?;
            let mut lines = vec![
                JournalLine { company_id, account_id: ca.bank, debit: applied_pay, credit: 0, label: format!("Cash receipt {invoice_ref}") },
                JournalLine { company_id, account_id: ca.ar, debit: 0, credit: applied_pay, label: format!("AR settle {invoice_ref}") },
            ];
            if vat_delta > 0 {
                lines.push(JournalLine { company_id, account_id: def_acct, debit: vat_delta, credit: 0, label: format!("Release Ist VAT {invoice_ref}") });
                lines.push(JournalLine { company_id, account_id: due_acct, debit: 0, credit: vat_delta, label: format!("Payable UStVA VAT {invoice_ref}") });
            }
            let mv = db.post_journal_move(&format!("IST-PAY-{invoice_ref}-{}", next.paid_so_far_minor), &JournalMove {
                id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                reference: format!("IST-PAY-{invoice_ref}-{}", next.paid_so_far_minor), lines,
            })?;
            db.conn.execute(
                "UPDATE cash_basis_vat_invoices SET paid_minor = ?1, released_vat_minor = ?2 WHERE id = ?3",
                params![to_i64(next.paid_so_far_minor)?, to_i64(next.released_vat_minor)?, id],
            )?;
            Ok((
                CashBasisStatus {
                    id: to_u64(id)?, invoice_ref: invoice_ref.to_owned(), invoice_move_id: to_u64(inv_move_id)?,
                    gross_minor: next.gross_minor, total_vat_minor: next.total_vat_minor,
                    paid_minor: next.paid_so_far_minor, released_vat_minor: next.released_vat_minor,
                    deferred_remaining_minor: cash_basis_deferred_remaining(next),
                },
                vat_delta,
                mv.move_id.unwrap_or(0),
            ))
        })
    }

    /// Revalue an open foreign-currency item at `closing_rate_micro`, posting balanced unrealized FX gain/loss.
    #[expect(clippy::too_many_arguments, reason = "FX revaluation parameters map directly to schema columns")]
    pub fn revalue_fx_open_item(
        &mut self,
        company_id: CompanyId,
        ref_code: &str,
        currency: &str,
        foreign_minor: MinorUnits,
        booking_rate_micro: u64,
        closing_rate_micro: u64,
        reverse_next_period: bool,
    ) -> Result<FxRevalResult, StoreError> {
        let old_home = convert_fx_minor(foreign_minor, booking_rate_micro);
        let new_home = convert_fx_minor(foreign_minor, closing_rate_micro);
        let entry = compute_fx_reval_entry(old_home, new_home);
        let period = current_period_id();
        let next_period = if period % 100 >= 12 { (period / 100 + 1) * 100 + 1 } else { period + 1 };
        self.run_atomic_tx("fx_reval", |db| {
            let ca = db.chart_accounts(company_id)?;
            db.ensure_phase3_account(company_id, ca.fx_gain, "Ertraege aus Waehrungsumrechnung", "revenue")?;
            db.ensure_phase3_account(company_id, ca.fx_loss, "Aufwendungen aus Waehrungsumrechnung", "expense")?;
            let (reval_move_id, reval_committed) = if entry.asset_debit > 0 {
                let res = db.post_journal_move(&format!("FX-REVAL-{ref_code}-{period}"), &JournalMove {
                    id: 0, company_id, period_id: period, state: MoveState::Draft, reference: format!("FX-REVAL-{ref_code}-{period}"),
                    lines: vec![
                        JournalLine { company_id, account_id: ca.ar, debit: entry.asset_debit, credit: 0, label: format!("FX gain {currency} {ref_code}") },
                        JournalLine { company_id, account_id: ca.fx_gain, debit: 0, credit: entry.fx_gain_credit, label: format!("Unrealized FX gain {ref_code}") },
                    ],
                })?;
                (res.move_id, res.outcome == statera_core::idempotency::ApplyOutcome::Committed)
            } else if entry.asset_credit > 0 {
                let res = db.post_journal_move(&format!("FX-REVAL-{ref_code}-{period}"), &JournalMove {
                    id: 0, company_id, period_id: period, state: MoveState::Draft, reference: format!("FX-REVAL-{ref_code}-{period}"),
                    lines: vec![
                        JournalLine { company_id, account_id: ca.fx_loss, debit: entry.fx_loss_debit, credit: 0, label: format!("Unrealized FX loss {ref_code}") },
                        JournalLine { company_id, account_id: ca.ar, debit: 0, credit: entry.asset_credit, label: format!("FX loss {currency} {ref_code}") },
                    ],
                })?;
                (res.move_id, res.outcome == statera_core::idempotency::ApplyOutcome::Committed)
            } else { (None, true) };
            let reversed_move_id = if reverse_next_period && reval_move_id.is_some() {
                let rev = reverse_fx_reval_entry(entry);
                let lines = if rev.asset_debit > 0 {
                    vec![
                        JournalLine { company_id, account_id: ca.ar, debit: rev.asset_debit, credit: 0, label: format!("FX reval reversal {ref_code}") },
                        JournalLine { company_id, account_id: ca.fx_gain, debit: 0, credit: rev.fx_gain_credit, label: format!("FX reval reversal {ref_code}") },
                    ]
                } else {
                    vec![
                        JournalLine { company_id, account_id: ca.fx_loss, debit: rev.fx_loss_debit, credit: 0, label: format!("FX reval reversal {ref_code}") },
                        JournalLine { company_id, account_id: ca.ar, debit: 0, credit: rev.asset_credit, label: format!("FX reval reversal {ref_code}") },
                    ]
                };
                db.post_journal_move(&format!("FX-REV-{ref_code}-{next_period}"), &JournalMove {
                    id: 0, company_id, period_id: next_period, state: MoveState::Draft, reference: format!("FX-REV-{ref_code}-{next_period}"), lines,
                })?.move_id
            } else { None };

            if reval_committed {
                let now = Utc::now().to_rfc3339();
                db.conn.execute(
                    "INSERT INTO fx_open_items
                        (company_id, ref_code, currency, foreign_minor, booking_rate_micro, closing_rate_micro,
                         home_booked_minor, home_closing_minor, last_reval_move_id, reversed_move_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(company_id, ref_code) DO UPDATE SET
                        closing_rate_micro = excluded.closing_rate_micro, home_closing_minor = excluded.home_closing_minor,
                        last_reval_move_id = excluded.last_reval_move_id, reversed_move_id = excluded.reversed_move_id",
                    params![
                        to_i64(company_id)?, ref_code, currency, to_i64(foreign_minor)?, to_i64(booking_rate_micro)?,
                        to_i64(closing_rate_micro)?, to_i64(old_home)?, to_i64(new_home)?,
                        reval_move_id.map(to_i64).transpose()?, reversed_move_id.map(to_i64).transpose()?, now,
                    ],
                )?;
            }
            Ok(FxRevalResult { ref_code: ref_code.to_owned(), home_booked_minor: old_home, home_closing_minor: new_home, reval_move_id, reversed_move_id })
        })
    }

}
