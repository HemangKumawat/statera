//! CRM stage moves, unified `crm_contacts` metadata, inbox snippets, and bank reconciliation.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice9::{ContactMetaRow, InboxSnippetRow};

impl StateraDb {
    pub fn update_crm_opportunity_stage(
        &mut self,
        company_id: CompanyId,
        opp_id: u64,
        stage_name: &str,
        status_override: Option<&str>,
    ) -> Result<crate::slice6::CrmOpportunityRow, StoreError> {
        let status = match status_override {
            Some("won") => "won",
            Some("lost") => "lost",
            Some("open") => "open",
            _ => {
                if stage_name.eq_ignore_ascii_case("gewonnen")
                    || stage_name.eq_ignore_ascii_case("won")
                {
                    "won"
                } else if stage_name.eq_ignore_ascii_case("verloren")
                    || stage_name.eq_ignore_ascii_case("lost")
                {
                    "lost"
                } else {
                    "open"
                }
            }
        };
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        self.run_atomic_tx("update_crm_opportunity_stage", |db| {
            let changed = db.conn_ref().execute(
                "UPDATE crm_opportunities SET stage_name = ?1, status = ?2
                 WHERE company_id = ?3 AND id = ?4",
                params![stage_name, status, to_i64(company_id)?, to_i64(opp_id)?],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound(format!("crm opportunity {opp_id}")));
            }
            db.conn_ref().execute(
                "INSERT INTO record_chatter
                 (company_id, record_type, record_id, kind, author, body, due_date, done, created_at)
                 VALUES (?1, 'deal', ?2, 'system', 'Statera', ?3, '', 1, ?4)",
                params![
                    to_i64(company_id)?,
                    to_i64(opp_id)?,
                    format!("Stage changed to {stage_name} ({status})"),
                    now
                ],
            )?;
            let audit = format!("crm.opp.stage|id={opp_id}|stage={stage_name}|status={status}");
            signer.append_tx_company(db.conn_ref(), company_id, "crm.opp.stage", audit.as_bytes())?;
            Ok(())
        })?;
        self.get_crm_opportunity(opp_id)
    }

    /// Update contact metadata directly on the unified `crm_contacts` table (`D6`).
    pub fn upsert_contact_meta(&mut self, meta: &ContactMetaRow) -> Result<(), StoreError> {
        let updated = self.conn_ref().execute(
            "UPDATE crm_contacts
             SET lead_score = ?2, segment = ?3, company_name = ?4,
                 preferred_venue = ?5, notes = ?6, custom_fields_json = ?7
             WHERE id = ?1",
            params![
                to_i64(meta.contact_id)?,
                to_i64(meta.lead_score.min(100))?,
                meta.segment,
                meta.company_name,
                meta.preferred_venue,
                meta.notes,
                meta.custom_fields_json
            ],
        )?;
        if updated == 0 {
            return Err(StoreError::NotFound(format!("crm contact {}", meta.contact_id)));
        }
        Ok(())
    }

    pub fn update_contact_tags(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        tags: &[String],
    ) -> Result<(), StoreError> {
        let tags_json = serde_json::to_string(tags)?;
        self.conn_ref().execute(
            "UPDATE crm_contacts SET tags_json = ?1 WHERE company_id = ?2 AND id = ?3",
            params![tags_json, to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        Ok(())
    }

    pub fn list_contact_metas(&self) -> Result<Vec<ContactMetaRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, lead_score, segment, company_name, preferred_venue, notes, custom_fields_json
             FROM crm_contacts ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (cid, score, segment, company_name, preferred_venue, notes, custom_fields_json) =
                item?;
            out.push(ContactMetaRow {
                contact_id: to_u64(cid)?,
                lead_score: to_u64(score)?,
                segment,
                company_name,
                preferred_venue,
                notes,
                custom_fields_json,
            });
        }
        Ok(out)
    }

    pub fn list_contact_metas_for_company(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ContactMetaRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, lead_score, segment, company_name, preferred_venue, notes, custom_fields_json
             FROM crm_contacts WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (cid, score, segment, company_name, preferred_venue, notes, custom_fields_json) =
                item?;
            out.push(ContactMetaRow {
                contact_id: to_u64(cid)?,
                lead_score: to_u64(score)?,
                segment,
                company_name,
                preferred_venue,
                notes,
                custom_fields_json,
            });
        }
        Ok(out)
    }

    pub fn upsert_inbox_snippet(
        &mut self,
        company_id: CompanyId,
        title: &str,
        channel: &str,
        body: &str,
    ) -> Result<InboxSnippetRow, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO inbox_snippets (company_id, title, channel, body)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, title) DO UPDATE SET channel = excluded.channel, body = excluded.body",
            params![to_i64(company_id)?, title, channel, body],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM inbox_snippets WHERE company_id = ?1 AND title = ?2",
            params![to_i64(company_id)?, title],
            |r| r.get(0),
        )?;
        Ok(InboxSnippetRow {
            id: to_u64(id)?,
            title: title.to_owned(),
            channel: channel.to_owned(),
            body: body.to_owned(),
        })
    }

    pub fn list_inbox_snippets(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<InboxSnippetRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, title, channel, body FROM inbox_snippets WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, title, channel, body) = item?;
            out.push(InboxSnippetRow {
                id: to_u64(id)?,
                title,
                channel,
                body,
            });
        }
        Ok(out)
    }

    fn resolve_account_id(&self, company_id: CompanyId, code: u64) -> Result<u64, StoreError> {
        let found: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT code FROM accounts WHERE company_id = ?1 AND code = ?2 LIMIT 1",
                params![to_i64(company_id)?, to_i64(code)?],
                |r| r.get(0),
            )
            .optional()?;
        match found {
            Some(v) => to_u64(v),
            None => Err(StoreError::NotFound(format!("SKR03 account {code}"))),
        }
    }

    pub(crate) fn prior_settled_for_order(
        &self,
        company_id: CompanyId,
        order_ref: &str,
        exclude_tx_id: Option<u64>,
    ) -> Result<u64, StoreError> {
        let cid_i = to_i64(company_id)?;
        let ex_i = exclude_tx_id.map(to_i64).transpose()?.unwrap_or(-1);
        let bank_sum: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(amount_minor), 0) FROM bank_transactions
             WHERE company_id = ?1 AND (TRIM(matched_ref) = ?2 OR TRIM(matched_ref) = 'INV-' || ?2)
               AND is_credit = 1 AND move_id IS NOT NULL AND id != ?3",
            params![cid_i, order_ref, ex_i], |r| r.get(0),
        )?;
        let psp_sum: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND event_kind = 'capture'
               AND (TRIM(reference) = ?2 OR order_id = (SELECT id FROM sales_orders WHERE company_id = ?1 AND reference = ?2 LIMIT 1))",
            params![cid_i, order_ref], |r| r.get(0),
        )?;
        let ca = self.chart_accounts(company_id)?;
        let model_sum: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.credit_minor), 0) FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND l.account_id = ?2
               AND m.reference = 'RECON-MODEL-' || ?3",
            params![cid_i, to_i64(ca.ar)?, order_ref], |r| r.get(0),
        )?;
        to_u64(bank_sum.max(0).saturating_add(psp_sum.max(0)).saturating_add(model_sum.max(0)))
    }

    pub fn reconcile_bank_tx(
        &mut self,
        company_id: CompanyId,
        tx_id: u64,
        matched_ref: &str,
    ) -> Result<u64, StoreError> {
        self.run_atomic_tx("reconcile_bank_tx", |db| {
            let row: Option<(i64, i64, Option<i64>, String)> = db
                .conn_ref()
                .query_row(
                    "SELECT amount_minor, is_credit, move_id, COALESCE(matched_ref, '') FROM bank_transactions WHERE company_id = ?1 AND id = ?2",
                    params![to_i64(company_id)?, to_i64(tx_id)?],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((amount_i, is_credit, existing_move, existing_ref)) = row else {
                return Err(StoreError::NotFound(format!("bank transaction {tx_id}")));
            };
            let trimmed_ref = matched_ref.trim();
            let norm_ref = if is_credit != 0 {
                trimmed_ref.strip_prefix("INV-").unwrap_or(trimmed_ref)
            } else {
                trimmed_ref.strip_prefix("BILL-").unwrap_or(trimmed_ref)
            };
            let existing_trim = existing_ref.trim();
            let norm_existing = if is_credit != 0 {
                existing_trim.strip_prefix("INV-").unwrap_or(existing_trim)
            } else {
                existing_trim.strip_prefix("BILL-").unwrap_or(existing_trim)
            };
            if existing_move.is_some()
                && !norm_existing.is_empty()
                && !norm_ref.is_empty()
                && norm_existing != norm_ref
            {
                return Err(StoreError::Conflict(format!(
                    "bank transaction #{tx_id} is already reconciled to '{existing_trim}' and cannot be reassigned to '{trimmed_ref}'"
                )));
            }
            let cid_i = to_i64(company_id)?;
            let ca = db.chart_accounts(company_id)?;
            let vendor_adv_acc: u64 = if ca.bank == 1200 { 1518 } else { 1180 };
            let mut order_gross_opt: Option<u64> = None;
            let mut bill_gross_opt: Option<u64> = None;
            if is_credit != 0 && !norm_ref.is_empty() {
                let ord_row: Option<(i64, String)> = db.conn_ref().query_row(
                    "SELECT gross_total_minor, state FROM sales_orders WHERE company_id = ?1 AND reference = ?2 AND invoiced = 1",
                    params![cid_i, norm_ref], |r| Ok((r.get(0)?, r.get(1)?)),
                ).optional()?;
                if let Some((og, st)) = ord_row {
                    if st == "credited" {
                        return Err(StoreError::Conflict(format!("sales order '{norm_ref}' was credited (Storno) and has no open AR balance")));
                    }
                    order_gross_opt = Some(to_u64(og.max(0))?);
                }
            } else if is_credit == 0 && !norm_ref.is_empty() {
                let bill_row: Option<(i64, String)> = db.conn_ref().query_row(
                    "SELECT gross_minor, state FROM vendor_bills WHERE company_id = ?1 AND reference = ?2",
                    params![cid_i, norm_ref], |r| Ok((r.get(0)?, r.get(1)?)),
                ).optional()?;
                if let Some((bg, st)) = bill_row {
                    if !matches!(st.as_str(), "posted" | "partially_paid" | "paid") {
                        return Err(StoreError::Conflict(format!(
                            "vendor bill '{norm_ref}' is in state '{st}' and must be posted before bank reconciliation"
                        )));
                    }
                    bill_gross_opt = Some(to_u64(bg.max(0))?);
                }
            }
            let amount = to_u64(amount_i)?;
            let prior_paid = if is_credit != 0 && order_gross_opt.is_some() {
                db.prior_settled_for_order(company_id, norm_ref, Some(tx_id))?
            } else if is_credit == 0 && bill_gross_opt.is_some() {
                let bill_prefixed = format!("BILL-{norm_ref}");
                let s: i64 = db.conn_ref().query_row(
                    "SELECT COALESCE(SUM(amount_minor), 0) FROM bank_transactions
                     WHERE company_id = ?1 AND (TRIM(matched_ref) = ?2 OR TRIM(matched_ref) = ?3) AND is_credit = 0 AND move_id IS NOT NULL AND id != ?4",
                    params![cid_i, norm_ref, bill_prefixed, to_i64(tx_id)?], |r| r.get(0),
                )?;
                to_u64(s.max(0))?
            } else { 0 };
            let overpay = if let Some(og) = order_gross_opt {
                amount.saturating_sub(og.saturating_sub(prior_paid))
            } else if let Some(bg) = bill_gross_opt {
                amount.saturating_sub(bg.saturating_sub(prior_paid))
            } else { 0 };

            let move_id = if let Some(mid) = existing_move {
                // Imported CAMT.053/MT940 bank txs already posted full amount to AR/AP; reclassify any excess cleanly.
                let already_reconciled_same = norm_existing == norm_ref && !norm_ref.is_empty();
                if overpay > 0 && !already_reconciled_same {
                    let reclass_lines = if is_credit != 0 {
                        db.conn_ref().execute(
                            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Customer Advances / Overpayments', 'Erhaltene Anzahlungen / Kundenueberzahlungen', 'liability')",
                            params![cid_i, to_i64(ca.customer_advance_liability)?],
                        )?;
                        vec![
                            JournalLine { company_id, account_id: ca.ar, debit: overpay, credit: 0, label: format!("Reclassify AR overpayment {trimmed_ref}") },
                            JournalLine { company_id, account_id: ca.customer_advance_liability, debit: 0, credit: overpay, label: format!("Customer overpayment advance {trimmed_ref}") },
                        ]
                    } else {
                        db.conn_ref().execute(
                            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Vendor Advances / Overpayments', 'Geleistete Anzahlungen / Lieferantenueberzahlungen', 'asset')",
                            params![cid_i, to_i64(vendor_adv_acc)?],
                        )?;
                        vec![
                            JournalLine { company_id, account_id: vendor_adv_acc, debit: overpay, credit: 0, label: format!("Vendor overpayment advance {trimmed_ref}") },
                            JournalLine { company_id, account_id: ca.ap, debit: 0, credit: overpay, label: format!("Reclassify AP overpayment {trimmed_ref}") },
                        ]
                    };
                    let rjm = JournalMove {
                        id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                        reference: format!("RECLASS-OVERPAY-{tx_id}-{trimmed_ref}"), lines: reclass_lines,
                    };
                    let _ = db.post_journal_move(&format!("bank.recon.overpay:{company_id}:{tx_id}"), &rjm)?;
                }
                to_u64(mid)?
            } else {
                let bank_acc = db.resolve_account_id(company_id, ca.bank)?;
                let counterpart_acc = db.resolve_account_id(company_id, if is_credit != 0 { ca.ar } else { ca.ap })?;
                let clear_amt = amount.saturating_sub(overpay);
                let lines = if is_credit != 0 {
                    let mut ls = vec![JournalLine { company_id, account_id: bank_acc, debit: amount, credit: 0, label: format!("Bank receipt {matched_ref}") }];
                    if clear_amt > 0 {
                        ls.push(JournalLine { company_id, account_id: counterpart_acc, debit: 0, credit: clear_amt, label: format!("Clear AR {matched_ref}") });
                    }
                    if overpay > 0 {
                        db.conn_ref().execute(
                            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Customer Advances / Overpayments', 'Erhaltene Anzahlungen / Kundenueberzahlungen', 'liability')",
                            params![cid_i, to_i64(ca.customer_advance_liability)?],
                        )?;
                        ls.push(JournalLine { company_id, account_id: ca.customer_advance_liability, debit: 0, credit: overpay, label: format!("Customer overpayment advance {matched_ref}") });
                    }
                    ls
                } else {
                    let mut ls = vec![JournalLine { company_id, account_id: bank_acc, debit: 0, credit: amount, label: format!("Bank disbursement {matched_ref}") }];
                    if clear_amt > 0 {
                        ls.push(JournalLine { company_id, account_id: counterpart_acc, debit: clear_amt, credit: 0, label: format!("Clear AP {matched_ref}") });
                    }
                    if overpay > 0 {
                        db.conn_ref().execute(
                            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Vendor Advances / Overpayments', 'Geleistete Anzahlungen / Lieferantenueberzahlungen', 'asset')",
                            params![cid_i, to_i64(vendor_adv_acc)?],
                        )?;
                        ls.push(JournalLine { company_id, account_id: vendor_adv_acc, debit: overpay, credit: 0, label: format!("Vendor overpayment advance {matched_ref}") });
                    }
                    ls
                };
                let jm = JournalMove {
                    id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                    reference: format!("RECON-TX-{tx_id}-{matched_ref}"), lines,
                };
                db.post_journal_move(&format!("bank.recon:{company_id}:{tx_id}"), &jm)?.move_id.unwrap_or(0)
            };
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "UPDATE bank_transactions SET matched_ref = ?1, move_id = ?2 WHERE company_id = ?3 AND id = ?4",
                params![matched_ref, to_i64(move_id)?, cid_i, to_i64(tx_id)?],
            )?;
            if !trimmed_ref.is_empty() {
                if is_credit != 0 && let Some(og) = order_gross_opt {
                    let paid_sum = prior_paid.saturating_add(amount);
                    let next_state = if paid_sum >= og { "paid" } else { "partially_paid" };
                    tx.execute(
                        "UPDATE sales_orders SET state = ?1 WHERE company_id = ?2 AND reference = ?3 AND invoiced = 1 AND state != 'credited'",
                        params![next_state, cid_i, norm_ref],
                    )?;
                } else if is_credit == 0 && let Some(bg) = bill_gross_opt {
                    let paid_sum = prior_paid.saturating_add(amount);
                    let next_state = if paid_sum >= bg { "paid" } else { "partially_paid" };
                    tx.execute(
                        "UPDATE vendor_bills SET state = ?1 WHERE company_id = ?2 AND reference = ?3 AND state IN ('posted', 'partially_paid')",
                        params![next_state, cid_i, norm_ref],
                    )?;
                }
            }
            let audit = format!("bank.reconcile|tx={tx_id}|ref={matched_ref}|move={move_id}");
            signer.append_tx_company(&tx, company_id, "bank.reconcile", audit.as_bytes())?;
            tx.commit()?;
            Ok(move_id)
        })
    }
}
