//! `SupportDesk` visitor sessions, Unified Inbox bridge, and AI-to-Human Escalation / Resolution.

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use statera_core::CompanyId;
use statera_core::attribution::SixChannel;
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::support_desk::{SupportMessageRow, SupportSessionRow};

impl StateraDb {
    /// Get or create a visitor support session bound to `company_id` and `session_token`.
    #[expect(clippy::too_many_arguments, reason = "visitor session upsert metadata")]
    pub fn upsert_support_session(
        &mut self,
        company_id: CompanyId,
        session_token: Option<&str>,
        visitor_name: &str,
        visitor_email: &str,
        visitor_phone: &str,
        page_url: &str,
        page_title: &str,
    ) -> Result<SupportSessionRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        if let Some(tok) = session_token.map(str::trim).filter(|s| !s.is_empty())
            && let Some(existing) = self.get_support_session_by_token(company_id, tok)?
        {
            let next_name = if visitor_name.trim().is_empty() {
                existing.visitor_name.as_str()
            } else {
                visitor_name.trim()
            };
            let next_email = if visitor_email.trim().is_empty() {
                existing.visitor_email.as_str()
            } else {
                visitor_email.trim()
            };
            let next_phone = if visitor_phone.trim().is_empty() {
                existing.visitor_phone.as_str()
            } else {
                visitor_phone.trim()
            };
            let next_url = if page_url.trim().is_empty() {
                existing.page_url.as_str()
            } else {
                page_url.trim()
            };
            let next_title = if page_title.trim().is_empty() {
                existing.page_title.as_str()
            } else {
                page_title.trim()
            };
            self.conn.execute(
                "UPDATE support_sessions
                 SET visitor_name = ?1, visitor_email = ?2, visitor_phone = ?3,
                     page_url = ?4, page_title = ?5, updated_at = ?6
                 WHERE company_id = ?7 AND id = ?8",
                params![
                    next_name,
                    next_email,
                    next_phone,
                    next_url,
                    next_title,
                    now,
                    to_i64(company_id)?,
                    to_i64(existing.id)?,
                ],
            )?;
            return self
                .get_support_session(company_id, existing.id)?
                .ok_or_else(|| StoreError::NotFound(format!("support session #{}", existing.id)));
        }

        let token = format!("sup_{}", random_token_hex(16)?);
        let vname = if visitor_name.trim().is_empty() {
            "Website Visitor"
        } else {
            visitor_name.trim()
        };
        let vemail = visitor_email.trim().to_ascii_lowercase();
        let synthetic_email = if vemail.is_empty() {
            format!("{}@widget.statera.local", &token[..14])
        } else {
            vemail.clone()
        };
        let contact = self.find_or_insert_public_crm_contact(
            company_id,
            vname,
            &synthetic_email,
            visitor_phone.trim(),
            "support_widget",
            Some(&token),
        )?;
        self.conn.execute(
            "INSERT INTO support_sessions
             (company_id, session_token, contact_id, visitor_name, visitor_email, visitor_phone,
              page_url, page_title, status, escalated_to_human, escalation_reason, ai_resolved,
              otp_verified_email, otp_verified_until, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'ai_active', 0, '', 0, '', 0, ?9, ?9)",
            params![
                to_i64(company_id)?,
                token,
                to_i64(contact.id)?,
                vname,
                vemail,
                visitor_phone.trim(),
                if page_url.trim().is_empty() { "/" } else { page_url.trim() },
                page_title.trim(),
                now,
            ],
        )?;
        let id = to_u64(self.conn.last_insert_rowid())?;
        self.get_support_session(company_id, id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{id}")))
    }

    pub fn get_support_session(
        &self,
        company_id: CompanyId,
        session_id: u64,
    ) -> Result<Option<SupportSessionRow>, StoreError> {
        self.conn
            .query_row(
                "SELECT id, company_id, session_token, contact_id, visitor_name, visitor_email,
                        visitor_phone, page_url, page_title, status, escalated_to_human,
                        escalation_reason, ai_resolved, otp_verified_email, otp_verified_until,
                        created_at, updated_at
                 FROM support_sessions WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(session_id)?],
                map_session_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn get_support_session_by_token(
        &self,
        company_id: CompanyId,
        session_token: &str,
    ) -> Result<Option<SupportSessionRow>, StoreError> {
        self.conn
            .query_row(
                "SELECT id, company_id, session_token, contact_id, visitor_name, visitor_email,
                        visitor_phone, page_url, page_title, status, escalated_to_human,
                        escalation_reason, ai_resolved, otp_verified_email, otp_verified_until,
                        created_at, updated_at
                 FROM support_sessions WHERE company_id = ?1 AND session_token = ?2",
                params![to_i64(company_id)?, session_token.trim()],
                map_session_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_support_sessions(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<SupportSessionRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, company_id, session_token, contact_id, visitor_name, visitor_email,
                    visitor_phone, page_url, page_title, status, escalated_to_human,
                    escalation_reason, ai_resolved, otp_verified_email, otp_verified_until,
                    created_at, updated_at
             FROM support_sessions WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(limit.max(1))?], map_session_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Append a message to a support session AND mirror it into Unified Inbox (`crm_inbox_messages`).
    pub fn append_support_message(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        sender_role: &str,
        body: &str,
        citations_json: &str,
        action_taken: &str,
    ) -> Result<SupportMessageRow, StoreError> {
        let sess = self
            .get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO support_messages
             (company_id, session_id, sender_role, body, citations_json, action_taken, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                to_i64(session_id)?,
                sender_role.trim(),
                body.trim(),
                citations_json,
                action_taken.trim(),
                now,
            ],
        )?;
        let msg_id = to_u64(self.conn.last_insert_rowid())?;
        self.conn.execute(
            "UPDATE support_sessions SET updated_at = ?1 WHERE company_id = ?2 AND id = ?3",
            params![now, to_i64(company_id)?, to_i64(session_id)?],
        )?;
        if let Some(cid_contact) = sess.contact_id {
            let ext_ref = format!("support_session:{session_id}");
            if sender_role == "visitor" {
                let _ = self.ingest_inbox_message(
                    company_id,
                    cid_contact,
                    SixChannel::Email,
                    "web_widget_visitor",
                    body.trim(),
                    &ext_ref,
                );
            } else if sender_role == "agent" || sender_role == "ai" {
                let mtype = if sender_role == "ai" {
                    "web_widget_ai"
                } else {
                    "web_widget_agent"
                };
                let _ = self.send_inbox_reply(company_id, cid_contact, SixChannel::Email, mtype, body.trim());
            }
        }
        Ok(SupportMessageRow {
            id: msg_id,
            session_id,
            sender_role: sender_role.trim().to_owned(),
            body: body.trim().to_owned(),
            citations_json: citations_json.to_owned(),
            action_taken: action_taken.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn list_support_messages(
        &self,
        company_id: CompanyId,
        session_id: u64,
    ) -> Result<Vec<SupportMessageRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, sender_role, body, citations_json, action_taken, created_at
             FROM support_messages WHERE company_id = ?1 AND session_id = ?2 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(session_id)?], |r| {
            Ok(SupportMessageRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                session_id: to_u64(r.get::<_, i64>(1)?).unwrap_or(0),
                sender_role: r.get(2)?,
                body: r.get(3)?,
                citations_json: r.get(4)?,
                action_taken: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Escalate a widget session to a human agent (disables AI auto-reply unconditionally).
    pub fn escalate_support_session(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        reason: &str,
    ) -> Result<SupportSessionRow, StoreError> {
        let sess = self
            .get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE support_sessions
             SET status = 'escalated', escalated_to_human = 1, escalation_reason = ?1, updated_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![reason.trim(), now, to_i64(company_id)?, to_i64(session_id)?],
        )?;
        if let Some(cid_contact) = sess.contact_id {
            let note = format!(
                "[AI → Human Handoff] Widget session #{session_id} escalated ({}). Page: {}.",
                reason.trim(),
                sess.page_url
            );
            let _ = self.add_chatter(company_id, "contact", cid_contact, "note", "SupportDesk AI", &note, "");
        }
        self.get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))
    }

    /// Toggle human takeover / resume AI on a session.
    pub fn set_support_session_takeover(
        &self,
        company_id: CompanyId,
        session_id: u64,
        human_takeover: bool,
    ) -> Result<SupportSessionRow, StoreError> {
        let next_status = if human_takeover { "escalated" } else { "ai_active" };
        self.conn.execute(
            "UPDATE support_sessions SET status = ?1, escalated_to_human = ?2, updated_at = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![
                next_status,
                i64::from(human_takeover),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(session_id)?,
            ],
        )?;
        self.get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))
    }

    /// Mark a support session resolved (counting toward `$0/resolution` deflection when `by_ai = true`).
    pub fn resolve_support_session(
        &self,
        company_id: CompanyId,
        session_id: u64,
        by_ai: bool,
    ) -> Result<SupportSessionRow, StoreError> {
        self.conn.execute(
            "UPDATE support_sessions
             SET status = 'resolved',
                 ai_resolved = CASE WHEN ?1 = 1 AND escalated_to_human = 0 THEN 1 ELSE ai_resolved END,
                 updated_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![
                i64::from(by_ai),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(session_id)?,
            ],
        )?;
        self.get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))
    }
}

fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SupportSessionRow> {
    Ok(SupportSessionRow {
        id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: to_u64(r.get::<_, i64>(1)?).unwrap_or(1),
        session_token: r.get(2)?,
        contact_id: r.get::<_, Option<i64>>(3)?.and_then(|v| to_u64(v).ok()),
        visitor_name: r.get(4)?,
        visitor_email: r.get(5)?,
        visitor_phone: r.get(6)?,
        page_url: r.get(7)?,
        page_title: r.get(8)?,
        status: r.get(9)?,
        escalated_to_human: r.get::<_, i64>(10)? != 0,
        escalation_reason: r.get(11)?,
        ai_resolved: r.get::<_, i64>(12)? != 0,
        otp_verified_email: r.get(13)?,
        otp_verified_until: r.get(14)?,
        created_at: r.get(15)?,
        updated_at: r.get(16)?,
    })
}
