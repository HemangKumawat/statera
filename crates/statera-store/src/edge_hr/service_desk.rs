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
    /// Bill a subscription line applying exact Lean-proved Service vs Goods day-count proration (chart & § 19 `UStG` aware).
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
        let ca = self.chart_accounts(company_id)?;
        let is_ku = self.check_kleinunternehmer_for_sale(company_id, billed)?;
        let rate_bps = if is_ku { 0 } else { 1900 };
        let sum = summarize_de_invoice(&[InvoiceLine {
            description: format!("Subscription {sub_ref}"),
            net_minor: billed,
            rate_bps,
        }]);
        let mut lines = vec![
            JournalLine { company_id, account_id: ca.ar, debit: sum.gross_total, credit: 0, label: format!("Subscription AR {sub_ref}") },
            JournalLine { company_id, account_id: if is_ku { ca.rev0 } else { ca.rev19 }, debit: 0, credit: billed, label: format!("Subscription revenue {sub_ref}") },
        ];
        if sum.vat_19 > 0 {
            lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: sum.vat_19, label: format!("Subscription VAT 19% {sub_ref}") });
        }
        let mv = self.post_journal_move(&format!("C{company_id}:SUB-PRORATE-{sub_ref}"), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("SUB-PRORATE-{sub_ref}"),
            lines,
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
        let ca = self.chart_accounts(company_id)?;
        let is_ku = self.check_kleinunternehmer_for_sale(company_id, net)?;
        let rate_bps = if is_ku { 0 } else { 1900 };
        let sum = summarize_de_invoice(&[InvoiceLine {
            description: format!("Field Service {project_name}"),
            net_minor: net,
            rate_bps,
        }]);
        let mut lines = vec![
            JournalLine { company_id, account_id: ca.ar, debit: sum.gross_total, credit: 0, label: format!("FS AR {customer_name}") },
            JournalLine { company_id, account_id: if is_ku { ca.rev0 } else { ca.rev19 }, debit: 0, credit: net, label: format!("FS Timesheet {technician}") },
        ];
        if sum.vat_19 > 0 {
            lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: sum.vat_19, label: format!("FS VAT 19% {project_name}") });
        }
        let mv = self.post_journal_move(&format!("C{company_id}:FS-INV-{project_name}"), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("FS-INV-{project_name}"),
            lines,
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
            let is_ku = db.get_company_legal_profile(company_id)?.kleinunternehmer_active;
            let sum = summarize_de_invoice(&[InvoiceLine {
                description: description.to_owned(),
                net_minor,
                rate_bps: vat_rate_bps,
            }]);
            let (expense_debit, vat) = if is_ku {
                // § 19 Abs. 1 S. 4 UStG: Kleinunternehmer may not deduct Vorsteuer — expense full gross.
                (sum.gross_total, 0)
            } else {
                (net_minor, sum.vat_19.saturating_add(sum.vat_7))
            };
            let vat_acct = if vat_rate_bps == 700 { ca.input_vat7 } else { ca.input_vat19 };
            let mut lines = vec![
                JournalLine { company_id, account_id: ca.travel_expense, debit: expense_debit, credit: 0, label: format!("Expense {employee_name}: {description}") },
                JournalLine { company_id, account_id: ca.ap, debit: 0, credit: sum.gross_total, label: format!("Reimburse {employee_name}") },
            ];
            if vat > 0 {
                lines.push(JournalLine { company_id, account_id: vat_acct, debit: vat, credit: 0, label: format!("Input VAT {description}") });
            }
            let claim_nonce = Utc::now().timestamp_nanos_opt().unwrap_or(0);
            let idem_key = format!("C{company_id}:EXP-{employee_name}-{claim_nonce}");
            let mv = db.post_journal_move(&idem_key, &JournalMove {
                id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                reference: format!("EXP-{claim_nonce}"), lines,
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

    /// Generate a **DATEV LODAS** ASCII wage-data import file (`[Allgemein]` + `[Satzbeschreibung]` + `[Bewegungsdaten]`).
    pub fn export_datev_lodas(&self, company_id: CompanyId, month_key: &str) -> Result<String, StoreError> {
        use std::fmt::Write as _;
        let mk = month_key.trim();
        let valid_mk = mk.len() == 7 && mk.as_bytes()[4] == b'-'
            && mk[0..4].bytes().all(|b| b.is_ascii_digit())
            && mk[5..7].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m));
        if !valid_mk {
            return Err(StoreError::Integrity(format!("invalid LODAS month_key '{mk}': expected YYYY-MM")));
        }
        let comp = self.get_company(company_id)?;
        let (bnr, mnr) = (comp.beraternummer.trim(), comp.mandantennummer.trim());
        let is_valid_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if (!bnr.is_empty() && !is_valid_digits(bnr)) || (!mnr.is_empty() && !is_valid_digits(mnr)) {
            return Err(StoreError::Integrity("DATEV LODAS beraternummer and mandantennummer must contain ASCII digits only".to_owned()));
        }
        if self.is_latched_de_prod()? && (bnr.is_empty() || mnr.is_empty()) {
            return Err(StoreError::Integrity("DATEV LODAS export in de_prod requires numeric company beraternummer and mandantennummer".to_owned()));
        }
        let berater = if bnr.is_empty() { "1001" } else { bnr };
        let mandant = if mnr.is_empty() { "1" } else { mnr };
        let lodas_month = format!("01.{}.{}", &mk[5..7], &mk[0..4]);
        let fmt_de_cents = |v: i64| -> String {
            let sign = if v < 0 { "-" } else { "" };
            let a = v.unsigned_abs();
            format!("{sign}{},{:02}", a / 100, a % 100)
        };
        let mut out = format!(
            "[Allgemein]\r\nZiel=LODAS\r\nVersion_SST=1.0\r\nBeraterNr={berater}\r\nMandantenNr={mandant}\r\nFeldtrennzeichen=;\r\nZahlenkomma=,\r\nDatumsformat=TT.MM.JJJJ\r\n\r\n\
             [Satzbeschreibung]\r\n1;u_lod_bwd_buchung_standard;pnr#bwd;la_eigene#bwd;bs_nr#bwd;wert#bwd;abrechnung_monat#bwd;\r\n\r\n\
             [Bewegungsdaten]\r\n",
        );
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        {
            let mut chk = self.conn.prepare(
                "SELECT w.personal_nr, w.hourly_rate_minor, e.work_date, e.net_work_mins, e.gross_minor
                 FROM staff_time_entries e JOIN staff_workers w ON w.id = e.worker_id
                 WHERE e.company_id = ?1 AND e.month_key = ?2",
            )?;
            let entries = chk.query_map(params![to_i64(company_id)?, mk], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?))
            })?;
            for item in entries {
                let (pnr, rate_i, wdate, mins_i, gross_i) = item?;
                let rate_u = to_u64(rate_i.max(0))?;
                let mins_u = to_u64(mins_i.max(0))?;
                let gross_u = to_u64(gross_i.max(0))?;
                let active = statera_core::statutory_rules::resolve_mindestlohn(&rp, &wdate);
                let below_rate = rate_u == 0
                    || statera_core::statutory_rules::eval_mindestlohn(&rp, &wdate, rate_u)
                        == statera_core::statutory_rules::WageCheckDecision::RejectBelowMindestlohn;
                let below_gross = mins_u > 0 && u128::from(gross_u) * 60 < u128::from(active.hourly_minor) * u128::from(mins_u);
                if below_rate || below_gross {
                    let eff_hourly = if mins_u > 0 { u64::try_from((u128::from(gross_u) * 60) / u128::from(mins_u)).unwrap_or(0) } else { rate_u };
                    let shown = rate_u.min(eff_hourly);
                    return Err(StoreError::Integrity(format!(
                        "DATEV LODAS export blocked for pnr '{pnr}': wage €{:.2}/h is below statutory Mindestlohn €{:.2}/h on {wdate}",
                        f64::from(u32::try_from(shown).unwrap_or(u32::MAX)) / 100.0,
                        f64::from(u32::try_from(active.hourly_minor).unwrap_or(u32::MAX)) / 100.0
                    )));
                }
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT w.personal_nr, COALESCE(SUM(e.net_work_mins), 0), COALESCE(SUM(e.gross_minor), 0), COALESCE(SUM(e.tax_free_surcharge_minor), 0)
             FROM staff_time_entries e
             JOIN staff_workers w ON w.id = e.worker_id
             WHERE e.company_id = ?1 AND e.month_key = ?2
             GROUP BY w.personal_nr ORDER BY w.personal_nr",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, mk], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        for row in rows {
            let (pnr, mins, gross, sur) = row?;
            let clean_pnr: String = pnr.chars().filter(|c| !c.is_control() && *c != ';').collect();
            let _ = write!(out, "1;{clean_pnr};200;1;{};{lodas_month};\r\n", fmt_de_cents(gross));
            if sur > 0 {
                let _ = write!(out, "1;{clean_pnr};305;1;{};{lodas_month};\r\n", fmt_de_cents(sur));
            }
            let _ = write!(out, "* pnr={clean_pnr} hours_mins={mins}\r\n");
        }
        Ok(out)
    }
}
