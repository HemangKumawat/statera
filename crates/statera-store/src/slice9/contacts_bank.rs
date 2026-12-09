//! CRM stage moves, unified `crm_contacts` metadata, inbox snippets, and bank reconciliation.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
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
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE crm_opportunities SET stage_name = ?1, status = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![stage_name, status, to_i64(company_id)?, to_i64(opp_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("crm opportunity {opp_id}")));
        }
        tx.execute(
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
        signer.append_tx(&tx, "crm.opp.stage", audit.as_bytes())?;
        tx.commit()?;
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

    pub fn reconcile_bank_tx(
        &mut self,
        company_id: CompanyId,
        tx_id: u64,
        matched_ref: &str,
    ) -> Result<u64, StoreError> {
        let row: Option<(i64, i64, Option<i64>)> = self
            .conn_ref()
            .query_row(
                "SELECT amount_minor, is_credit, move_id FROM bank_transactions WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(tx_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((amount_i, is_credit, existing_move)) = row else {
            return Err(StoreError::NotFound(format!("bank transaction {tx_id}")));
        };
        let amount = to_u64(amount_i)?;
        let move_id = if let Some(mid) = existing_move {
            to_u64(mid)?
        } else {
            let bank_acc = self.resolve_account_id(company_id, 1200)?;
            let counterpart_acc = self.resolve_account_id(
                company_id,
                if is_credit != 0 { 1400 } else { 1600 },
            )?;
            let lines = if is_credit != 0 {
                vec![
                    JournalLine {
                        company_id,
                        account_id: bank_acc,
                        debit: amount,
                        credit: 0,
                        label: format!("Bank receipt {matched_ref}"),
                    },
                    JournalLine {
                        company_id,
                        account_id: counterpart_acc,
                        debit: 0,
                        credit: amount,
                        label: format!("Clear AR {matched_ref}"),
                    },
                ]
            } else {
                vec![
                    JournalLine {
                        company_id,
                        account_id: counterpart_acc,
                        debit: amount,
                        credit: 0,
                        label: format!("Clear AP {matched_ref}"),
                    },
                    JournalLine {
                        company_id,
                        account_id: bank_acc,
                        debit: 0,
                        credit: amount,
                        label: format!("Bank disbursement {matched_ref}"),
                    },
                ]
            };
            let jm = JournalMove {
                id: 0,
                company_id,
                period_id: current_period_id(),
                state: MoveState::Draft,
                reference: format!("RECON-TX-{tx_id}-{matched_ref}"),
                lines,
            };
            let cmd_key = format!("bank.recon:{company_id}:{tx_id}");
            let post = self.post_journal_move(&cmd_key, &jm)?;
            post.move_id.unwrap_or(0)
        };
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE bank_transactions SET matched_ref = ?1, move_id = ?2 WHERE company_id = ?3 AND id = ?4",
            params![matched_ref, to_i64(move_id)?, to_i64(company_id)?, to_i64(tx_id)?],
        )?;
        let audit = format!("bank.reconcile|tx={tx_id}|ref={matched_ref}|move={move_id}");
        signer.append_tx(&tx, "bank.reconcile", audit.as_bytes())?;
        tx.commit()?;
        Ok(move_id)
    }
}
