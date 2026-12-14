//! Wave 3.3 Subscriptions (Service vs Goods Proration), Field Service Planning Worksheets,
//! Timesheet-to-Invoice, Helpdesk SLA Tickets (deterministic pause/breach clock), and Expenses.

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::operations::{ProductKind, prorate_minor, update_sla_failed};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProratedSubscriptionInvoice {
    pub product_kind: ProductKind,
    pub full_minor: MinorUnits,
    pub billed_minor: MinorUnits,
    pub gl_move_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorksheetInvoiceResult {
    pub worksheet_id: u64,
    pub net_minor: MinorUnits,
    pub vat_minor: MinorUnits,
    pub gross_minor: MinorUnits,
    pub gl_move_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelpdeskTicketRow {
    pub id: u64,
    pub subject: String,
    pub sla_target_mins: u64,
    pub elapsed_mins: u64,
    pub paused: bool,
    pub breached: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpensePostResult {
    pub claim_id: u64,
    pub net_minor: MinorUnits,
    pub vat_minor: MinorUnits,
    pub gross_minor: MinorUnits,
    pub gl_move_id: u64,
}

impl StateraDb {
    /// Bill a subscription line applying exact Lean-proved Service vs Goods day-count proration.
    pub fn bill_subscription_prorated(
        &mut self,
        company_id: CompanyId,
        sub_ref: &str,
        kind: ProductKind,
        full_minor: MinorUnits,
        remaining_days: u64,
        period_days: u64,
    ) -> Result<ProratedSubscriptionInvoice, StoreError> {
        let billed = prorate_minor(kind, full_minor, remaining_days, period_days);
        let mv = self.post_journal_move(&format!("C{company_id}:SUB-PRORATE-{sub_ref}"), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("SUB-PRORATE-{sub_ref}"),
            lines: vec![
                JournalLine { company_id, account_id: 1400, debit: billed, credit: 0, label: format!("Subscription AR {sub_ref}") },
                JournalLine { company_id, account_id: 8400, debit: 0, credit: billed, label: format!("Subscription revenue {sub_ref}") },
            ],
        })?;
        Ok(ProratedSubscriptionInvoice {
            product_kind: kind,
            full_minor,
            billed_minor: billed,
            gl_move_id: mv.move_id.unwrap_or(0),
        })
    }

    /// Create a Field Service Planning Worksheet and immediately convert logged hours into a balanced GL invoice.
    pub fn invoice_field_worksheet(
        &mut self,
        company_id: CompanyId,
        project_name: &str,
        customer_name: &str,
        technician: &str,
        hours_minutes: u64,
        hourly_rate_minor: MinorUnits,
    ) -> Result<WorksheetInvoiceResult, StoreError> {
        let net = u64::try_from((u128::from(hourly_rate_minor) * u128::from(hours_minutes)) / 60).unwrap_or(0);
        let sum = summarize_de_invoice(&[InvoiceLine {
            description: format!("Field Service {project_name}"),
            net_minor: net,
            rate_bps: 1900,
        }]);
        let mv = self.post_journal_move(&format!("C{company_id}:FS-INV-{project_name}"), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("FS-INV-{project_name}"),
            lines: vec![
                JournalLine { company_id, account_id: 1400, debit: sum.gross_total, credit: 0, label: format!("FS AR {customer_name}") },
                JournalLine { company_id, account_id: 8400, debit: 0, credit: net, label: format!("FS Timesheet {technician}") },
                JournalLine { company_id, account_id: 1776, debit: 0, credit: sum.vat_19, label: format!("FS VAT 19% {project_name}") },
            ],
        })?;
        self.conn.execute(
            "INSERT INTO field_worksheets (company_id, project_name, customer_name, technician, hours_minutes, hourly_rate_minor, status, invoice_move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'invoiced', ?7, ?8)",
            params![
                to_i64(company_id)?,
                project_name,
                customer_name,
                technician,
                to_i64(hours_minutes)?,
                to_i64(hourly_rate_minor)?,
                to_i64(mv.move_id.unwrap_or(0))?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(WorksheetInvoiceResult {
            worksheet_id: to_u64(self.conn.last_insert_rowid())?,
            net_minor: net,
            vat_minor: sum.vat_19,
            gross_minor: sum.gross_total,
            gl_move_id: mv.move_id.unwrap_or(0),
        })
    }

    /// Create a Helpdesk SLA ticket, pause/resume its clock, or advance elapsed time (sticky breach per Lean proof).
    pub fn create_helpdesk_ticket(
        &self,
        company_id: CompanyId,
        subject: &str,
        priority: &str,
        sla_target_mins: u64,
    ) -> Result<HelpdeskTicketRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO helpdesk_tickets (company_id, subject, priority, sla_target_mins, elapsed_mins, paused, breached, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, 0, 0, 'open', ?5, ?5)",
            params![to_i64(company_id)?, subject, priority, to_i64(sla_target_mins)?, now],
        )?;
        Ok(HelpdeskTicketRow {
            id: to_u64(self.conn.last_insert_rowid())?,
            subject: subject.to_owned(),
            sla_target_mins,
            elapsed_mins: 0,
            paused: false,
            breached: false,
            status: "open".to_owned(),
        })
    }

    pub fn advance_helpdesk_sla(
        &self,
        company_id: CompanyId,
        ticket_id: u64,
        add_mins: u64,
        set_paused: Option<bool>,
    ) -> Result<HelpdeskTicketRow, StoreError> {
        let (subj, target, elapsed, paused_i, breached_i, status): (String, i64, i64, i64, i64, String) =
            self.conn.query_row(
                "SELECT subject, sla_target_mins, elapsed_mins, paused, breached, status
                 FROM helpdesk_tickets WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(ticket_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?;
        let paused_before = paused_i != 0;
        let next_paused = set_paused.unwrap_or(paused_before);
        let target_u = to_u64(target)?;
        let elapsed_u = if paused_before {
            to_u64(elapsed)?
        } else {
            to_u64(elapsed)?.saturating_add(add_mins)
        };
        let next_breached = update_sla_failed(breached_i != 0, elapsed_u > target_u);
        self.conn.execute(
            "UPDATE helpdesk_tickets SET elapsed_mins = ?1, paused = ?2, breached = ?3, updated_at = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![
                to_i64(elapsed_u)?,
                i64::from(next_paused),
                i64::from(next_breached),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(ticket_id)?,
            ],
        )?;
        Ok(HelpdeskTicketRow {
            id: ticket_id,
            subject: subj,
            sla_target_mins: target_u,
            elapsed_mins: elapsed_u,
            paused: next_paused,
            breached: next_breached,
            status,
        })
    }

    /// Submit and post an Employee Expense Claim atomically (chart-aware `SKR03`/`SKR04`/`SKR42`).
    pub fn post_expense_claim(
        &mut self,
        company_id: CompanyId,
        employee_name: &str,
        description: &str,
        net_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<ExpensePostResult, StoreError> {
        crate::db::ledger::validate_de_vat_rate_bps(vat_rate_bps)?;
        self.run_atomic_tx("post_expense_claim", |db| {
            let ca = db.chart_accounts(company_id)?;
            for (id, nm, kd) in [
                (ca.travel_expense, "Reisekosten / Spesen", "expense"),
                (ca.input_vat19, "Vorsteuer 19%", "asset"),
                (ca.input_vat7, "Vorsteuer 7%", "asset"),
                (ca.ap, "Verbindlichkeiten Mitarbeiter", "liability"),
            ] {
                db.conn.execute(
                    "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
                    params![to_i64(company_id)?, to_i64(id)?, nm, kd],
                )?;
            }
            let sum = summarize_de_invoice(&[InvoiceLine {
                description: description.to_owned(),
                net_minor,
                rate_bps: vat_rate_bps,
            }]);
            let vat = sum.vat_19.saturating_add(sum.vat_7);
            let vat_acct = if vat_rate_bps == 700 { ca.input_vat7 } else { ca.input_vat19 };
            let mut lines = vec![
                JournalLine { company_id, account_id: ca.travel_expense, debit: net_minor, credit: 0, label: format!("Expense {employee_name}: {description}") },
                JournalLine { company_id, account_id: ca.ap, debit: 0, credit: sum.gross_total, label: format!("Reimburse {employee_name}") },
            ];
            if vat > 0 {
                lines.push(JournalLine { company_id, account_id: vat_acct, debit: vat, credit: 0, label: format!("Input VAT {description}") });
            }
            let claim_nonce = Utc::now().timestamp_nanos_opt().unwrap_or(0);
            let idem_key = format!("C{company_id}:EXP-{employee_name}-{claim_nonce}");
            let mv = db.post_journal_move(&idem_key, &JournalMove {
                id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                reference: format!("EXP-{employee_name}"), lines,
            })?;
            if mv.outcome == statera_core::idempotency::ApplyOutcome::DuplicateNoop {
                return Err(StoreError::Conflict(format!("duplicate expense claim idempotency key '{idem_key}'")));
            }
            db.conn.execute(
                "INSERT INTO expense_claims (company_id, employee_name, description, net_minor, vat_rate_bps, status, gl_move_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'posted', ?6, ?7)",
                params![
                    to_i64(company_id)?, employee_name, description, to_i64(net_minor)?,
                    to_i64(vat_rate_bps)?, to_i64(mv.move_id.unwrap_or(0))?, Utc::now().to_rfc3339(),
                ],
            )?;
            Ok(ExpensePostResult {
                claim_id: to_u64(db.conn.last_insert_rowid())?,
                net_minor,
                vat_minor: vat,
                gross_minor: sum.gross_total,
                gl_move_id: mv.move_id.unwrap_or(0),
            })
        })
    }
}
