//! `SupportDesk` Tickets & Customer Portal Threads (Public + OTP-verified Private Threads).

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::support_desk::{SupportTicketReplyRow, SupportTicketRow};

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "support ticket creation fields")]
    pub fn create_support_ticket(
        &self,
        company_id: CompanyId,
        session_id: Option<u64>,
        contact_id: Option<u64>,
        requester_name: &str,
        requester_email: &str,
        subject: &str,
        body: &str,
        visibility: &str,
        priority: &str,
        resolved_by_ai: bool,
    ) -> Result<SupportTicketRow, StoreError> {
        if subject.trim().is_empty() {
            return Err(StoreError::Integrity("Ticket subject cannot be empty".to_owned()));
        }
        let vis = if visibility.eq_ignore_ascii_case("public") {
            "public"
        } else {
            "private"
        };
        let prio = match priority.trim().to_ascii_lowercase().as_str() {
            "low" => "low",
            "high" => "high",
            "urgent" => "urgent",
            _ => "normal",
        };
        let status = if resolved_by_ai { "resolved" } else { "open" };
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM support_tickets WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let ticket_number = format!("SUP-{:04}", count + 1);
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO support_tickets
             (company_id, ticket_number, session_id, contact_id, requester_email, requester_name,
              subject, body, visibility, status, priority, assignee, resolved_by_ai, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, '', ?12, ?13, ?13)",
            params![
                to_i64(company_id)?,
                ticket_number,
                session_id.map(to_i64).transpose()?,
                contact_id.map(to_i64).transpose()?,
                requester_email.trim().to_ascii_lowercase(),
                if requester_name.trim().is_empty() { "Guest" } else { requester_name.trim() },
                subject.trim(),
                body.trim(),
                vis,
                status,
                prio,
                i64::from(resolved_by_ai),
                now,
            ],
        )?;
        let id = to_u64(self.conn.last_insert_rowid())?;
        self.get_support_ticket(company_id, id)?
            .ok_or_else(|| StoreError::NotFound(format!("support ticket #{id}")))
    }

    pub fn get_support_ticket(
        &self,
        company_id: CompanyId,
        ticket_id: u64,
    ) -> Result<Option<SupportTicketRow>, StoreError> {
        self.conn
            .query_row(
                "SELECT id, company_id, ticket_number, session_id, contact_id, requester_email,
                        requester_name, subject, body, visibility, status, priority, assignee,
                        resolved_by_ai, created_at, updated_at
                 FROM support_tickets WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(ticket_id)?],
                map_ticket_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_support_tickets(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SupportTicketRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, company_id, ticket_number, session_id, contact_id, requester_email,
                    requester_name, subject, body, visibility, status, priority, assignee,
                    resolved_by_ai, created_at, updated_at
             FROM support_tickets WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], map_ticket_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// List tickets visible on Customer Portal: all `public` threads plus `private` threads belonging
    /// strictly to `verified_email` (never leaks another customer's private tickets).
    pub fn list_portal_tickets(
        &self,
        company_id: CompanyId,
        verified_email: Option<&str>,
    ) -> Result<Vec<SupportTicketRow>, StoreError> {
        let all = self.list_support_tickets(company_id)?;
        Ok(all
            .into_iter()
            .filter(|t| {
                t.visibility == "public"
                    || verified_email
                        .is_some_and(|em| !em.is_empty() && t.requester_email.eq_ignore_ascii_case(em))
            })
            .collect())
    }

    pub fn add_support_ticket_reply(
        &self,
        company_id: CompanyId,
        ticket_id: u64,
        author_role: &str,
        author_name: &str,
        body: &str,
    ) -> Result<SupportTicketReplyRow, StoreError> {
        let _ = self
            .get_support_ticket(company_id, ticket_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support ticket #{ticket_id}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO support_ticket_replies (company_id, ticket_id, author_role, author_name, body, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                to_i64(ticket_id)?,
                author_role.trim(),
                author_name.trim(),
                body.trim(),
                now,
            ],
        )?;
        let id = to_u64(self.conn.last_insert_rowid())?;
        self.conn.execute(
            "UPDATE support_tickets SET updated_at = ?1 WHERE company_id = ?2 AND id = ?3",
            params![now, to_i64(company_id)?, to_i64(ticket_id)?],
        )?;
        Ok(SupportTicketReplyRow {
            id,
            ticket_id,
            author_role: author_role.trim().to_owned(),
            author_name: author_name.trim().to_owned(),
            body: body.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn list_support_ticket_replies(
        &self,
        company_id: CompanyId,
        ticket_id: u64,
    ) -> Result<Vec<SupportTicketReplyRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, ticket_id, author_role, author_name, body, created_at
             FROM support_ticket_replies
             WHERE company_id = ?1 AND ticket_id = ?2
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(ticket_id)?], |r| {
            Ok(SupportTicketReplyRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                ticket_id: to_u64(r.get::<_, i64>(1)?).unwrap_or(0),
                author_role: r.get(2)?,
                author_name: r.get(3)?,
                body: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    pub fn update_support_ticket_status(
        &self,
        company_id: CompanyId,
        ticket_id: u64,
        status: &str,
        assignee: Option<&str>,
    ) -> Result<SupportTicketRow, StoreError> {
        let norm_status = match status.trim().to_ascii_lowercase().as_str() {
            "pending_customer" => "pending_customer",
            "escalated" => "escalated",
            "resolved" => "resolved",
            "closed" => "closed",
            _ => "open",
        };
        self.conn.execute(
            "UPDATE support_tickets
             SET status = ?1, assignee = COALESCE(?2, assignee), updated_at = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![
                norm_status,
                assignee.map(str::trim),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(ticket_id)?,
            ],
        )?;
        self.get_support_ticket(company_id, ticket_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support ticket #{ticket_id}")))
    }
}

fn map_ticket_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SupportTicketRow> {
    Ok(SupportTicketRow {
        id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: to_u64(r.get::<_, i64>(1)?).unwrap_or(1),
        ticket_number: r.get(2)?,
        session_id: r.get::<_, Option<i64>>(3)?.and_then(|v| to_u64(v).ok()),
        contact_id: r.get::<_, Option<i64>>(4)?.and_then(|v| to_u64(v).ok()),
        requester_email: r.get(5)?,
        requester_name: r.get(6)?,
        subject: r.get(7)?,
        body: r.get(8)?,
        visibility: r.get(9)?,
        status: r.get(10)?,
        priority: r.get(11)?,
        assignee: r.get(12)?,
        resolved_by_ai: r.get::<_, i64>(13)? != 0,
        created_at: r.get(14)?,
        updated_at: r.get(15)?,
    })
}
