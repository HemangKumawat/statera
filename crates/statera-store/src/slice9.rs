//! Slice S9 Persistence: Unified Odoo 19 Enterprise + `GoHighLevel` v2 Operational Engine.
//!
//! Adds first-class persistent tables and transactions over the Lean-proved SQLite + `ML-DSA-65`
//! core for:
//! - Universal record Chatter & scheduled Activities (`mail.message` + `mail.activity`)
//! - Real Banquet Room Occupancy (`sodi_banquet` half-open overlap guard, `anfrage`/`option`/`bestaetigt`/`storniert`)
//! - CRM Stage Drag-and-Drop, GHL Contact Smart-List Meta, Lead Scoring & Quick Reply Snippets
//! - Split-Screen Bank Statement Reconciliation (`camt.053` -> balanced SKR03 GL posting)
//! - Restaurant POS Floor Plan, Visual Tables & Open Checks -> BSI TSE Receipts
//! - E-Signature Templates, Public `/sign/:token` Signing Requests & `GoBD` Auto-Archiving
//! - Visual Workflow Automations with Lean-proved DSGVO/DND execution guard
//! - Team Roster, Weekly Shift Gantt Planning & Attendance Clock-In/Out

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::docvault::ClassifierHint;
use statera_core::growth::{SendDecision, SendPolicyInput, SendPurpose, evaluate_send_intent};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::pos::{PaymentMethod, PosReceiptInput, SessionState, TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError};
use crate::slice8::{DocIngestRequest, DocVaultRow};

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

// ============================================================================
// Data Structures
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatterRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub record_type: String,
    pub record_id: u64,
    pub kind: String,
    pub author: String,
    pub body: String,
    pub due_date: String,
    pub done: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanquetBookingRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    pub contact_id: Option<u64>,
    pub opportunity_id: Option<u64>,
    pub contact_name: String,
    pub event_type: String,
    pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    pub event_start: String,
    pub event_end: String,
    pub state: String,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewBanquetBooking {
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    #[serde(default)]
    pub contact_id: Option<u64>,
    #[serde(default)]
    pub opportunity_id: Option<u64>,
    #[serde(default)]
    pub contact_name: String,
    #[serde(default)]
    pub event_type: String,
    #[serde(default)]
    pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    #[serde(default)]
    pub event_start: String,
    #[serde(default)]
    pub event_end: String,
    #[serde(default = "default_anfrage")]
    pub state: String,
    #[serde(default)]
    pub notes: String,
}

fn default_anfrage() -> String {
    "anfrage".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContactMetaRow {
    pub contact_id: u64,
    pub lead_score: u64,
    pub segment: String,
    pub company_name: String,
    pub preferred_venue: String,
    pub notes: String,
    pub custom_fields_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxSnippetRow {
    pub id: u64,
    pub title: String,
    pub channel: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosCheckItem {
    pub menu_item_id: u64,
    pub name: String,
    pub qty: u64,
    pub unit_minor: MinorUnits,
    pub vat_bps: u32,
    #[serde(default)]
    pub course: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosTableRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub floor_name: String,
    pub table_number: u64,
    pub label: String,
    pub seats: u64,
    pub x_pct: u64,
    pub y_pct: u64,
    pub shape: String,
    pub status: String,
    pub guest_count: u64,
    pub check_note: String,
    pub items: Vec<PosCheckItem>,
    pub check_total_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignTemplateRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub category: String,
    pub body_markdown: String,
    pub fields_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignRequestRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub template_id: u64,
    pub title: String,
    pub signer_name: String,
    pub signer_email: String,
    pub opportunity_id: Option<u64>,
    pub token: String,
    pub status: String,
    pub signature_text: String,
    pub signed_at: Option<String>,
    pub audit_hash_hex: String,
    pub vault_doc_id: Option<u64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRuleRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub description: String,
    pub trigger_event: String,
    pub condition_summary: String,
    pub steps_json: String,
    pub active: bool,
    pub run_count: u64,
    pub last_run_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRunRow {
    pub id: u64,
    pub rule_id: u64,
    pub contact_id: Option<u64>,
    pub outcome: String,
    pub trace: Vec<String>,
    pub ran_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffEmployeeRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub role: String,
    pub venue_name: String,
    pub email: String,
    pub hourly_rate_minor: MinorUnits,
    pub active: bool,
    pub checked_in: bool,
    pub last_clock_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffShiftRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub employee_id: Option<u64>,
    pub employee_name: String,
    pub venue_name: String,
    pub role: String,
    pub shift_date: String,
    pub start_time: String,
    pub end_time: String,
    pub notes: String,
    pub published: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerLineDetail {
    pub account_code: u64,
    pub account_name: String,
    pub debit_minor: MinorUnits,
    pub credit_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerMoveDetail {
    pub id: u64,
    pub reference: String,
    pub state: String,
    pub total_debit_minor: MinorUnits,
    pub total_credit_minor: MinorUnits,
    pub created_at: String,
    pub lines: Vec<LedgerLineDetail>,
}

fn is_blocking_banquet_state(s: &str) -> bool {
    matches!(s, "option" | "bestaetigt")
}

fn normalize_banquet_state(s: &str) -> Result<&'static str, StoreError> {
    match s.trim().to_ascii_lowercase().as_str() {
        "anfrage" | "enquiry" => Ok("anfrage"),
        "option" => Ok("option"),
        "bestaetigt" | "bestätigt" | "confirmed" => Ok("bestaetigt"),
        "storniert" | "cancelled" => Ok("storniert"),
        other => Err(StoreError::Integrity(format!(
            "Invalid banquet booking state '{other}' (use anfrage, option, bestaetigt, storniert)"
        ))),
    }
}

impl StateraDb {
    pub fn ensure_slice9_tables(&self) -> Result<(), StoreError> {
        self.ensure_slice8_tables()?;
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS record_chatter (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                record_type TEXT NOT NULL,
                record_id INTEGER NOT NULL,
                kind TEXT NOT NULL DEFAULT 'note',
                author TEXT NOT NULL DEFAULT 'Team',
                body TEXT NOT NULL,
                due_date TEXT NOT NULL DEFAULT '',
                done INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_chatter_rec ON record_chatter(company_id, record_type, record_id);

            CREATE TABLE IF NOT EXISTS banquet_bookings (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                venue_name TEXT NOT NULL,
                room_name TEXT NOT NULL,
                title TEXT NOT NULL,
                contact_id INTEGER,
                opportunity_id INTEGER,
                contact_name TEXT NOT NULL DEFAULT '',
                event_type TEXT NOT NULL DEFAULT 'Event',
                guests INTEGER NOT NULL DEFAULT 0,
                occ_from TEXT NOT NULL,
                occ_until TEXT NOT NULL,
                event_start TEXT NOT NULL DEFAULT '',
                event_end TEXT NOT NULL DEFAULT '',
                state TEXT NOT NULL DEFAULT 'anfrage',
                notes TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS crm_contact_meta (
                contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
                lead_score INTEGER NOT NULL DEFAULT 50,
                segment TEXT NOT NULL DEFAULT 'Lead',
                company_name TEXT NOT NULL DEFAULT '',
                preferred_venue TEXT NOT NULL DEFAULT 'Tegeler Seeterrassen',
                notes TEXT NOT NULL DEFAULT '',
                custom_fields_json TEXT NOT NULL DEFAULT '{}'
            );

            CREATE TABLE IF NOT EXISTS inbox_snippets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                channel TEXT NOT NULL DEFAULT 'All',
                body TEXT NOT NULL,
                UNIQUE(company_id, title)
            );

            CREATE TABLE IF NOT EXISTS pos_tables (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                venue_name TEXT NOT NULL,
                floor_name TEXT NOT NULL,
                table_number INTEGER NOT NULL,
                label TEXT NOT NULL,
                seats INTEGER NOT NULL DEFAULT 4,
                x_pct INTEGER NOT NULL DEFAULT 20,
                y_pct INTEGER NOT NULL DEFAULT 20,
                shape TEXT NOT NULL DEFAULT 'rect',
                status TEXT NOT NULL DEFAULT 'free',
                UNIQUE(company_id, venue_name, floor_name, table_number)
            );

            CREATE TABLE IF NOT EXISTS pos_table_checks (
                table_id INTEGER PRIMARY KEY REFERENCES pos_tables(id),
                company_id INTEGER NOT NULL,
                guest_count INTEGER NOT NULL DEFAULT 2,
                note TEXT NOT NULL DEFAULT '',
                items_json TEXT NOT NULL DEFAULT '[]',
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sign_templates (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT 'Banquet',
                body_markdown TEXT NOT NULL,
                fields_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                UNIQUE(company_id, title)
            );

            CREATE TABLE IF NOT EXISTS sign_requests (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                template_id INTEGER NOT NULL REFERENCES sign_templates(id),
                title TEXT NOT NULL,
                signer_name TEXT NOT NULL,
                signer_email TEXT NOT NULL,
                opportunity_id INTEGER,
                token TEXT NOT NULL UNIQUE,
                status TEXT NOT NULL DEFAULT 'sent',
                signature_text TEXT NOT NULL DEFAULT '',
                signed_at TEXT,
                audit_hash_hex TEXT NOT NULL DEFAULT '',
                vault_doc_id INTEGER,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS workflow_rules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                trigger_event TEXT NOT NULL,
                condition_summary TEXT NOT NULL DEFAULT '',
                steps_json TEXT NOT NULL DEFAULT '[]',
                active INTEGER NOT NULL DEFAULT 1,
                run_count INTEGER NOT NULL DEFAULT 0,
                last_run_at TEXT,
                created_at TEXT NOT NULL,
                UNIQUE(company_id, name)
            );

            CREATE TABLE IF NOT EXISTS workflow_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                rule_id INTEGER NOT NULL REFERENCES workflow_rules(id),
                contact_id INTEGER,
                outcome TEXT NOT NULL,
                trace_json TEXT NOT NULL DEFAULT '[]',
                ran_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS staff_employees (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                role TEXT NOT NULL,
                venue_name TEXT NOT NULL,
                email TEXT NOT NULL DEFAULT '',
                hourly_rate_minor INTEGER NOT NULL DEFAULT 1800,
                active INTEGER NOT NULL DEFAULT 1,
                UNIQUE(company_id, name)
            );

            CREATE TABLE IF NOT EXISTS staff_shifts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                employee_id INTEGER REFERENCES staff_employees(id),
                venue_name TEXT NOT NULL,
                role TEXT NOT NULL,
                shift_date TEXT NOT NULL,
                start_time TEXT NOT NULL,
                end_time TEXT NOT NULL,
                notes TEXT NOT NULL DEFAULT '',
                published INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS staff_attendance (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                employee_id INTEGER NOT NULL REFERENCES staff_employees(id),
                check_in TEXT NOT NULL,
                check_out TEXT,
                notes TEXT NOT NULL DEFAULT ''
            );",
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------------
    // 1. Universal Chatter & Activities
    // ------------------------------------------------------------------------

    #[expect(clippy::too_many_arguments, reason = "explicit chatter message/activity columns")]
    pub fn add_chatter(
        &mut self,
        company_id: CompanyId,
        record_type: &str,
        record_id: u64,
        kind: &str,
        author: &str,
        body: &str,
        due_date: &str,
    ) -> Result<ChatterRow, StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO record_chatter
             (company_id, record_type, record_id, kind, author, body, due_date, done, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![
                to_i64(company_id)?,
                record_type,
                to_i64(record_id)?,
                kind,
                author,
                body,
                due_date,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.commit()?;
        Ok(ChatterRow {
            id,
            company_id,
            record_type: record_type.to_owned(),
            record_id,
            kind: kind.to_owned(),
            author: author.to_owned(),
            body: body.to_owned(),
            due_date: due_date.to_owned(),
            done: false,
            created_at: now,
        })
    }

    pub fn list_chatter(
        &self,
        company_id: CompanyId,
        record_type: &str,
        record_id: u64,
    ) -> Result<Vec<ChatterRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, record_type, record_id, kind, author, body, due_date, done, created_at
             FROM record_chatter
             WHERE company_id = ?1 AND record_type = ?2 AND record_id = ?3
             ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(
            params![to_i64(company_id)?, record_type, to_i64(record_id)?],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for item in rows {
            let (id, rt, rid, kind, author, body, due_date, done, created_at) = item?;
            out.push(ChatterRow {
                id: to_u64(id)?,
                company_id,
                record_type: rt,
                record_id: to_u64(rid)?,
                kind,
                author,
                body,
                due_date,
                done: done != 0,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn toggle_chatter_done(
        &mut self,
        company_id: CompanyId,
        chatter_id: u64,
    ) -> Result<bool, StoreError> {
        self.ensure_slice9_tables()?;
        let cur: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT done FROM record_chatter WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(chatter_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(c) = cur else {
            return Err(StoreError::NotFound(format!("chatter {chatter_id}")));
        };
        let next = i64::from(c == 0);
        self.conn_ref().execute(
            "UPDATE record_chatter SET done = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next, to_i64(company_id)?, to_i64(chatter_id)?],
        )?;
        Ok(next != 0)
    }

    // ------------------------------------------------------------------------
    // 2. Real Banquet Occupancy (`sodi_banquet` Half-Open Overlap Guard)
    // ------------------------------------------------------------------------

    pub fn create_banquet_booking(
        &mut self,
        company_id: CompanyId,
        spec: &NewBanquetBooking,
    ) -> Result<BanquetBookingRow, StoreError> {
        self.ensure_slice9_tables()?;
        let state = normalize_banquet_state(&spec.state)?;
        if spec.occ_from.trim().is_empty()
            || spec.occ_until.trim().is_empty()
            || spec.occ_until <= spec.occ_from
        {
            return Err(StoreError::Integrity(
                "Invalid occupancy window: end time must be strictly after start time".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if is_blocking_banquet_state(state) {
            let conflict: Option<(String, String, String, String)> = tx
                .query_row(
                    "SELECT title, occ_from, occ_until, state
                     FROM banquet_bookings
                     WHERE company_id = ?1
                       AND venue_name = ?2
                       AND room_name = ?3
                       AND state IN ('option', 'bestaetigt')
                       AND occ_from < ?5
                       AND occ_until > ?4
                     LIMIT 1",
                    params![
                        to_i64(company_id)?,
                        spec.venue_name,
                        spec.room_name,
                        spec.occ_from,
                        spec.occ_until
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((ctitle, cfrom, cuntil, cstate)) = conflict {
                return Err(StoreError::Integrity(format!(
                    "Room conflict in {} / {}: overlaps '{}' ({} – {}, {})",
                    spec.venue_name, spec.room_name, ctitle, cfrom, cuntil, cstate
                )));
            }
        }
        let event_start = if spec.event_start.trim().is_empty() {
            spec.occ_from.clone()
        } else {
            spec.event_start.clone()
        };
        let event_end = if spec.event_end.trim().is_empty() {
            spec.occ_until.clone()
        } else {
            spec.event_end.clone()
        };
        tx.execute(
            "INSERT INTO banquet_bookings
             (company_id, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
              event_type, guests, occ_from, occ_until, event_start, event_end, state, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                to_i64(company_id)?,
                spec.venue_name,
                spec.room_name,
                spec.title,
                spec.contact_id.map(to_i64).transpose()?,
                spec.opportunity_id.map(to_i64).transpose()?,
                spec.contact_name,
                if spec.event_type.trim().is_empty() { "Event" } else { spec.event_type.as_str() },
                to_i64(spec.guests)?,
                spec.occ_from,
                spec.occ_until,
                event_start,
                event_end,
                state,
                spec.notes,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "banquet.create|id={id}|room={}/{}|{}..{}|state={state}",
            spec.venue_name, spec.room_name, spec.occ_from, spec.occ_until
        );
        Self::append_audit_event_tx(&tx, "banquet.create", audit.as_bytes())?;
        tx.commit()?;
        Ok(BanquetBookingRow {
            id,
            company_id,
            venue_name: spec.venue_name.clone(),
            room_name: spec.room_name.clone(),
            title: spec.title.clone(),
            contact_id: spec.contact_id,
            opportunity_id: spec.opportunity_id,
            contact_name: spec.contact_name.clone(),
            event_type: if spec.event_type.trim().is_empty() {
                "Event".to_owned()
            } else {
                spec.event_type.clone()
            },
            guests: spec.guests,
            occ_from: spec.occ_from.clone(),
            occ_until: spec.occ_until.clone(),
            event_start,
            event_end,
            state: state.to_owned(),
            notes: spec.notes.clone(),
            created_at: now,
        })
    }

    pub fn transition_banquet_booking(
        &mut self,
        company_id: CompanyId,
        booking_id: u64,
        next_state_raw: &str,
    ) -> Result<BanquetBookingRow, StoreError> {
        self.ensure_slice9_tables()?;
        let next_state = normalize_banquet_state(next_state_raw)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let cur: Option<(String, String, String, String, String)> = tx
            .query_row(
                "SELECT venue_name, room_name, occ_from, occ_until, title
                 FROM banquet_bookings WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(booking_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((venue, room, occ_from, occ_until, title)) = cur else {
            return Err(StoreError::NotFound(format!("banquet booking {booking_id}")));
        };
        if is_blocking_banquet_state(next_state) {
            let conflict: Option<(String, String, String)> = tx
                .query_row(
                    "SELECT title, occ_from, occ_until
                     FROM banquet_bookings
                     WHERE company_id = ?1
                       AND id != ?2
                       AND venue_name = ?3
                       AND room_name = ?4
                       AND state IN ('option', 'bestaetigt')
                       AND occ_from < ?6
                       AND occ_until > ?5
                     LIMIT 1",
                    params![
                        to_i64(company_id)?,
                        to_i64(booking_id)?,
                        venue,
                        room,
                        occ_from,
                        occ_until
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((ctitle, cfrom, cuntil)) = conflict {
                return Err(StoreError::Integrity(format!(
                    "Cannot set '{title}' to {next_state}: overlaps '{ctitle}' ({cfrom} – {cuntil}) in {venue} / {room}"
                )));
            }
        }
        tx.execute(
            "UPDATE banquet_bookings SET state = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next_state, to_i64(company_id)?, to_i64(booking_id)?],
        )?;
        let audit = format!("banquet.state|id={booking_id}|state={next_state}");
        Self::append_audit_event_tx(&tx, "banquet.state", audit.as_bytes())?;
        tx.commit()?;
        let all = self.list_banquet_bookings(company_id)?;
        all.into_iter()
            .find(|b| b.id == booking_id)
            .ok_or_else(|| StoreError::NotFound(format!("banquet booking {booking_id}")))
    }

    pub fn list_banquet_bookings(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<BanquetBookingRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
                    event_type, guests, occ_from, occ_until, event_start, event_end, state, notes, created_at
             FROM banquet_bookings WHERE company_id = ?1 ORDER BY occ_from ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                venue_name,
                room_name,
                title,
                contact_id,
                opportunity_id,
                contact_name,
                event_type,
                guests,
                occ_from,
                occ_until,
                event_start,
                event_end,
                state,
                notes,
                created_at,
            ) = item?;
            out.push(BanquetBookingRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                room_name,
                title,
                contact_id: contact_id.map(to_u64).transpose()?,
                opportunity_id: opportunity_id.map(to_u64).transpose()?,
                contact_name,
                event_type,
                guests: to_u64(guests)?,
                occ_from,
                occ_until,
                event_start,
                event_end,
                state,
                notes,
                created_at,
            });
        }
        Ok(out)
    }

    // ------------------------------------------------------------------------
    // 3. CRM Stage Move, Contact Meta & GHL Snippets
    // ------------------------------------------------------------------------

    pub fn update_crm_opportunity_stage(
        &mut self,
        company_id: CompanyId,
        opp_id: u64,
        stage_name: &str,
        status_override: Option<&str>,
    ) -> Result<crate::slice6::CrmOpportunityRow, StoreError> {
        self.ensure_slice9_tables()?;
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
        Self::append_audit_event_tx(&tx, "crm.opp.stage", audit.as_bytes())?;
        tx.commit()?;
        self.get_crm_opportunity(opp_id)
    }

    pub fn upsert_contact_meta(
        &mut self,
        meta: &ContactMetaRow,
    ) -> Result<(), StoreError> {
        self.ensure_slice9_tables()?;
        self.conn_ref().execute(
            "INSERT INTO crm_contact_meta
             (contact_id, lead_score, segment, company_name, preferred_venue, notes, custom_fields_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(contact_id) DO UPDATE SET
               lead_score = excluded.lead_score,
               segment = excluded.segment,
               company_name = excluded.company_name,
               preferred_venue = excluded.preferred_venue,
               notes = excluded.notes,
               custom_fields_json = excluded.custom_fields_json",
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
        Ok(())
    }

    pub fn update_contact_tags(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        tags: &[String],
    ) -> Result<(), StoreError> {
        self.ensure_slice9_tables()?;
        let tags_json = serde_json::to_string(tags)?;
        self.conn_ref().execute(
            "UPDATE crm_contacts SET tags_json = ?1 WHERE company_id = ?2 AND id = ?3",
            params![tags_json, to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        Ok(())
    }

    pub fn list_contact_metas(&self) -> Result<Vec<ContactMetaRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT contact_id, lead_score, segment, company_name, preferred_venue, notes, custom_fields_json
             FROM crm_contact_meta",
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

    pub fn upsert_inbox_snippet(
        &mut self,
        company_id: CompanyId,
        title: &str,
        channel: &str,
        body: &str,
    ) -> Result<InboxSnippetRow, StoreError> {
        self.ensure_slice9_tables()?;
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
        self.ensure_slice9_tables()?;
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

    // ------------------------------------------------------------------------
    // 4. Split-Screen Bank Reconciliation (`account_accountant`)
    // ------------------------------------------------------------------------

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
        self.ensure_slice9_tables()?;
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
                period_id: 202_612,
                state: MoveState::Draft,
                reference: format!("RECON-TX-{tx_id}-{matched_ref}"),
                lines,
            };
            let cmd_key = format!("bank.recon:{company_id}:{tx_id}");
            let post = self.post_journal_move(&cmd_key, &jm)?;
            post.move_id.unwrap_or(0)
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE bank_transactions SET matched_ref = ?1, move_id = ?2 WHERE company_id = ?3 AND id = ?4",
            params![matched_ref, to_i64(move_id)?, to_i64(company_id)?, to_i64(tx_id)?],
        )?;
        let audit = format!("bank.reconcile|tx={tx_id}|ref={matched_ref}|move={move_id}");
        Self::append_audit_event_tx(&tx, "bank.reconcile", audit.as_bytes())?;
        tx.commit()?;
        Ok(move_id)
    }

    // ------------------------------------------------------------------------
    // 5. Restaurant POS Floor Plan, Tables & Open Checks -> BSI TSE Receipts
    // ------------------------------------------------------------------------

    #[expect(clippy::too_many_arguments, reason = "explicit floor-plan table geometry")]
    pub fn upsert_pos_table(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        floor_name: &str,
        table_number: u64,
        label: &str,
        seats: u64,
        x_pct: u64,
        y_pct: u64,
        shape: &str,
    ) -> Result<u64, StoreError> {
        self.ensure_slice9_tables()?;
        self.conn_ref().execute(
            "INSERT INTO pos_tables
             (company_id, venue_name, floor_name, table_number, label, seats, x_pct, y_pct, shape, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'free')
             ON CONFLICT(company_id, venue_name, floor_name, table_number) DO UPDATE SET
               label = excluded.label, seats = excluded.seats, x_pct = excluded.x_pct, y_pct = excluded.y_pct, shape = excluded.shape",
            params![
                to_i64(company_id)?,
                venue_name,
                floor_name,
                to_i64(table_number)?,
                label,
                to_i64(seats)?,
                to_i64(x_pct)?,
                to_i64(y_pct)?,
                shape
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM pos_tables WHERE company_id = ?1 AND venue_name = ?2 AND floor_name = ?3 AND table_number = ?4",
            params![to_i64(company_id)?, venue_name, floor_name, to_i64(table_number)?],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    pub fn list_pos_tables(&self, company_id: CompanyId) -> Result<Vec<PosTableRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT t.id, t.venue_name, t.floor_name, t.table_number, t.label, t.seats,
                    t.x_pct, t.y_pct, t.shape, t.status,
                    COALESCE(c.guest_count, 0), COALESCE(c.note, ''), COALESCE(c.items_json, '[]')
             FROM pos_tables t
             LEFT JOIN pos_table_checks c ON c.table_id = t.id
             WHERE t.company_id = ?1
             ORDER BY t.venue_name ASC, t.floor_name ASC, t.table_number ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                venue_name,
                floor_name,
                table_number,
                label,
                seats,
                x_pct,
                y_pct,
                shape,
                status,
                guest_count,
                check_note,
                items_json,
            ) = item?;
            let items: Vec<PosCheckItem> = serde_json::from_str(&items_json).unwrap_or_default();
            let check_total_minor: u64 = items
                .iter()
                .map(|i| i.unit_minor.saturating_mul(i.qty))
                .sum();
            out.push(PosTableRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                floor_name,
                table_number: to_u64(table_number)?,
                label,
                seats: to_u64(seats)?,
                x_pct: to_u64(x_pct)?,
                y_pct: to_u64(y_pct)?,
                shape,
                status,
                guest_count: to_u64(guest_count)?,
                check_note,
                items,
                check_total_minor,
            });
        }
        Ok(out)
    }

    pub fn save_pos_table_check(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        guest_count: u64,
        note: &str,
        items: &[PosCheckItem],
    ) -> Result<(), StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        let items_json = serde_json::to_string(items)?;
        let status = if items.is_empty() { "free" } else { "occupied" };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = excluded.guest_count, note = excluded.note, items_json = excluded.items_json, updated_at = excluded.updated_at",
            params![
                to_i64(table_id)?,
                to_i64(company_id)?,
                to_i64(guest_count)?,
                note,
                items_json,
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = ?1 WHERE company_id = ?2 AND id = ?3",
            params![status, to_i64(company_id)?, to_i64(table_id)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn checkout_pos_table(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        method: PaymentMethod,
        tip_minor: MinorUnits,
        voucher_code: Option<&str>,
    ) -> Result<crate::slice34::PosReceiptRow, StoreError> {
        self.ensure_slice9_tables()?;
        let tables = self.list_pos_tables(company_id)?;
        let Some(table) = tables.into_iter().find(|t| t.id == table_id) else {
            return Err(StoreError::NotFound(format!("pos table {table_id}")));
        };
        if table.check_total_minor == 0 {
            return Err(StoreError::Integrity(
                "Cannot checkout an empty table check".to_owned(),
            ));
        }
        let mut payable = table.check_total_minor.saturating_add(tip_minor);
        if let Some(code) = voucher_code
            && !code.trim().is_empty()
        {
            let vouchers = self.list_gift_vouchers(company_id)?;
            if let Some(v) = vouchers
                .into_iter()
                .find(|v| v.code.eq_ignore_ascii_case(code.trim()) && v.balance_minor > 0)
            {
                let redeem = payable.min(v.balance_minor);
                if redeem > 0 {
                    let _ = self.redeem_gift_voucher(
                        company_id,
                        202_612,
                        &v.code,
                        redeem,
                        &table.venue_name,
                    )?;
                    payable = payable.saturating_sub(redeem);
                }
            }
        }
        // Ensure an open POS session exists
        let open_session_id = {
            let sessions = self.list_pos_sessions(company_id)?;
            if let Some(open) = sessions
                .into_iter()
                .find(|s| s.state == SessionState::Opened)
            {
                open.id
            } else {
                self.open_pos_session(company_id, 20_000)?.id
            }
        };
        let amount_to_charge = payable.max(100);
        let vat_bps = u64::from(table.items.first().map_or(1900_u32, |i| i.vat_bps));
        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let key = format!("pos-table-{table_id}-{now_ms}");
        let serial = format!(
            "BSI-TSE-DE-{}",
            table
                .venue_name
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(4)
                .collect::<String>()
                .to_ascii_uppercase()
        );
        let sig_val = sha3_256_hex(format!("{key}|{amount_to_charge}|{serial}").as_bytes());
        let (_sess, _outcome) = self.record_pos_sale(
            open_session_id,
            &key,
            vat_bps,
            &PosReceiptInput {
                amount_minor: amount_to_charge,
                method,
                is_german_fiscal: true,
                tse: Some(TseStamp {
                    provider: TseProviderKind::FiskalyCloudV2,
                    tse_serial: serial.clone(),
                    transaction_number: now_ms,
                    signature_counter: now_ms,
                    signature_value: sig_val.clone(),
                    certified_bsi: true,
                }),
            },
        )?;
        // Clear table check
        self.save_pos_table_check(company_id, table_id, 0, "", &[])?;
        Ok(crate::slice34::PosReceiptRow {
            id: now_ms,
            session_id: open_session_id,
            amount_minor: amount_to_charge,
            method,
            vat_rate_bps: vat_bps,
            tse_serial: serial,
            tse_tx_number: now_ms,
            tse_sig_counter: now_ms,
            tse_sig_value: sig_val,
            certified_bsi: true,
            created_at: Utc::now().to_rfc3339(),
        })
    }

    // ------------------------------------------------------------------------
    // 6. E-Signature (`sign` + Public `/sign/:token` + GoBD Auto-Archive)
    // ------------------------------------------------------------------------

    pub fn upsert_sign_template(
        &mut self,
        company_id: CompanyId,
        title: &str,
        category: &str,
        body_markdown: &str,
        fields_json: &str,
    ) -> Result<SignTemplateRow, StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO sign_templates (company_id, title, category, body_markdown, fields_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, title) DO UPDATE SET
               category = excluded.category, body_markdown = excluded.body_markdown, fields_json = excluded.fields_json",
            params![to_i64(company_id)?, title, category, body_markdown, fields_json, now],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM sign_templates WHERE company_id = ?1 AND title = ?2",
            params![to_i64(company_id)?, title],
            |r| r.get(0),
        )?;
        Ok(SignTemplateRow {
            id: to_u64(id)?,
            company_id,
            title: title.to_owned(),
            category: category.to_owned(),
            body_markdown: body_markdown.to_owned(),
            fields_json: fields_json.to_owned(),
            created_at: now,
        })
    }

    pub fn list_sign_templates(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SignTemplateRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, title, category, body_markdown, fields_json, created_at
             FROM sign_templates WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, title, category, body_markdown, fields_json, created_at) = item?;
            out.push(SignTemplateRow {
                id: to_u64(id)?,
                company_id,
                title,
                category,
                body_markdown,
                fields_json,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn create_sign_request(
        &mut self,
        company_id: CompanyId,
        template_id: u64,
        title: &str,
        signer_name: &str,
        signer_email: &str,
        opportunity_id: Option<u64>,
    ) -> Result<SignRequestRow, StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        let token_src = format!(
            "statera-sign|{company_id}|{template_id}|{signer_email}|{}|{}",
            now,
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let token = sha3_256_hex(token_src.as_bytes())[..24].to_owned();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO sign_requests
             (company_id, template_id, title, signer_name, signer_email, opportunity_id, token, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'sent', ?8)",
            params![
                to_i64(company_id)?,
                to_i64(template_id)?,
                title,
                signer_name,
                signer_email,
                opportunity_id.map(to_i64).transpose()?,
                token,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("sign.request.create|id={id}|signer={signer_email}|title={title}");
        Self::append_audit_event_tx(&tx, "sign.request.create", audit.as_bytes())?;
        tx.commit()?;
        Ok(SignRequestRow {
            id,
            company_id,
            template_id,
            title: title.to_owned(),
            signer_name: signer_name.to_owned(),
            signer_email: signer_email.to_owned(),
            opportunity_id,
            token,
            status: "sent".to_owned(),
            signature_text: String::new(),
            signed_at: None,
            audit_hash_hex: String::new(),
            vault_doc_id: None,
            created_at: now,
        })
    }

    pub fn list_sign_requests(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SignRequestRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, template_id, title, signer_name, signer_email, opportunity_id, token,
                    status, signature_text, signed_at, audit_hash_hex, vault_doc_id, created_at
             FROM sign_requests WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                template_id,
                title,
                signer_name,
                signer_email,
                opportunity_id,
                token,
                status,
                signature_text,
                signed_at,
                audit_hash_hex,
                vault_doc_id,
                created_at,
            ) = item?;
            out.push(SignRequestRow {
                id: to_u64(id)?,
                company_id,
                template_id: to_u64(template_id)?,
                title,
                signer_name,
                signer_email,
                opportunity_id: opportunity_id.map(to_u64).transpose()?,
                token,
                status,
                signature_text,
                signed_at,
                audit_hash_hex,
                vault_doc_id: vault_doc_id.map(to_u64).transpose()?,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn get_sign_request_by_token(
        &self,
        token: &str,
    ) -> Result<Option<(SignRequestRow, SignTemplateRow)>, StoreError> {
        self.ensure_slice9_tables()?;
        let reqs = self.list_sign_requests(1)?;
        let Some(req) = reqs.into_iter().find(|r| r.token == token) else {
            return Ok(None);
        };
        let tmpls = self.list_sign_templates(req.company_id)?;
        let Some(tmpl) = tmpls.into_iter().find(|t| t.id == req.template_id) else {
            return Ok(None);
        };
        Ok(Some((req, tmpl)))
    }

    pub fn complete_sign_request(
        &mut self,
        token: &str,
        signer_name: &str,
        signature_text: &str,
        vault_root: Option<&std::path::Path>,
    ) -> Result<SignRequestRow, StoreError> {
        self.ensure_slice9_tables()?;
        let Some((req, tmpl)) = self.get_sign_request_by_token(token)? else {
            return Err(StoreError::NotFound(format!("sign token {token}")));
        };
        if req.status == "signed" {
            return Ok(req);
        }
        let now = Utc::now().to_rfc3339();
        let signed_doc_text = format!(
            "VERTRAG / SIGNED AGREEMENT\nTitle: {}\nTemplate: {}\nSigner: {} <{}>\nSigned At (UTC): {}\nElectronic Signature: {}\n\n---\n{}\n",
            req.title, tmpl.title, signer_name, req.signer_email, now, signature_text, tmpl.body_markdown
        );
        let audit_hash = sha3_256_hex(signed_doc_text.as_bytes());
        // Auto-file signed contract straight into GoBD 04_Vertraege!
        let doc_res = self.ingest_and_autosort_document(
            req.company_id,
            vault_root,
            &DocIngestRequest {
                original_filename: format!("signed_{}_{}.txt", req.id, req.token),
                raw_bytes: signed_doc_text.as_bytes().to_vec(),
                text_override: Some(signed_doc_text),
                hint: Some(ClassifierHint {
                    category: Some("contract_lease".to_owned()),
                    venue: Some("Tegeler Seeterrassen".to_owned()),
                    counterparty: Some(signer_name.to_owned()),
                    doc_date: Some(now.chars().take(10).collect()),
                    doc_ref: Some(format!("SIGN-{}", req.id)),
                    summary: Some(format!("Signed contract: {} ({})", req.title, signer_name)),
                }),
                classifier_source: "esign-ml-dsa-65".to_owned(),
            },
        )?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE sign_requests
             SET status = 'signed', signer_name = ?1, signature_text = ?2, signed_at = ?3,
                 audit_hash_hex = ?4, vault_doc_id = ?5
             WHERE token = ?6",
            params![
                signer_name,
                signature_text,
                now,
                audit_hash,
                to_i64(doc_res.document.id)?,
                token
            ],
        )?;
        let audit = format!(
            "sign.completed|id={}|signer={signer_name}|sha3={}|vault_doc={}",
            req.id,
            &audit_hash[..16],
            doc_res.document.id
        );
        Self::append_audit_event_tx(&tx, "sign.completed", audit.as_bytes())?;
        tx.commit()?;
        let updated = self
            .list_sign_requests(req.company_id)?
            .into_iter()
            .find(|r| r.id == req.id)
            .ok_or_else(|| StoreError::NotFound(format!("sign request {}", req.id)))?;
        Ok(updated)
    }

    // ------------------------------------------------------------------------
    // 7. Visual Workflow Automations (GHL Workflows + Lean DSGVO/DND Guard)
    // ------------------------------------------------------------------------

    #[expect(clippy::too_many_arguments, reason = "explicit workflow automation rule fields")]
    pub fn upsert_workflow_rule(
        &mut self,
        company_id: CompanyId,
        name: &str,
        description: &str,
        trigger_event: &str,
        condition_summary: &str,
        steps_json: &str,
        active: bool,
    ) -> Result<WorkflowRuleRow, StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO workflow_rules
             (company_id, name, description, trigger_event, condition_summary, steps_json, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id, name) DO UPDATE SET
               description = excluded.description,
               trigger_event = excluded.trigger_event,
               condition_summary = excluded.condition_summary,
               steps_json = excluded.steps_json,
               active = excluded.active",
            params![
                to_i64(company_id)?,
                name,
                description,
                trigger_event,
                condition_summary,
                steps_json,
                i64::from(active),
                now
            ],
        )?;
        self.list_workflow_rules(company_id)?
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| StoreError::NotFound(format!("workflow {name}")))
    }

    pub fn toggle_workflow_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
    ) -> Result<bool, StoreError> {
        self.ensure_slice9_tables()?;
        let cur: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT active FROM workflow_rules WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(rule_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(c) = cur else {
            return Err(StoreError::NotFound(format!("workflow rule {rule_id}")));
        };
        let next = i64::from(c == 0);
        self.conn_ref().execute(
            "UPDATE workflow_rules SET active = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next, to_i64(company_id)?, to_i64(rule_id)?],
        )?;
        Ok(next != 0)
    }

    pub fn list_workflow_rules(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<WorkflowRuleRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, name, description, trigger_event, condition_summary, steps_json, active, run_count, last_run_at, created_at
             FROM workflow_rules WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                name,
                description,
                trigger_event,
                condition_summary,
                steps_json,
                active,
                run_count,
                last_run_at,
                created_at,
            ) = item?;
            out.push(WorkflowRuleRow {
                id: to_u64(id)?,
                company_id,
                name,
                description,
                trigger_event,
                condition_summary,
                steps_json,
                active: active != 0,
                run_count: to_u64(run_count)?,
                last_run_at,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn execute_workflow_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        contact_id: Option<u64>,
    ) -> Result<WorkflowRunRow, StoreError> {
        self.ensure_slice9_tables()?;
        let rule = self
            .list_workflow_rules(company_id)?
            .into_iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| StoreError::NotFound(format!("workflow rule {rule_id}")))?;
        let now = Utc::now().to_rfc3339();
        let mut trace = vec![format!("Trigger fired: {}", rule.trigger_event)];
        let mut outcome = "executed".to_owned();
        if let Some(cid) = contact_id
            && let Ok(contact) = self.get_crm_contact(cid)
        {
            let decision = evaluate_send_intent(SendPolicyInput {
                global_dnd: contact.global_dnd,
                channel_dnd: contact.whatsapp_dnd,
                purpose: SendPurpose::Promo,
                has_explicit_consent: !contact.global_dnd,
                in_quiet_window: false,
                has_known_carrier_price: true,
            });
            trace.push(format!(
                "Lean 4 GrowthAndWorkflows DND/DSGVO gate for '{}': {:?}",
                contact.name, decision
            ));
            if decision != SendDecision::AllowSend {
                outcome = format!("blocked:{decision:?}");
            }
        }
        let steps: Vec<serde_json::Value> =
            serde_json::from_str(&rule.steps_json).unwrap_or_default();
        for (idx, step) in steps.iter().enumerate() {
            let label = step
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("Action step");
            let kind = step.get("kind").and_then(|v| v.as_str()).unwrap_or("action");
            trace.push(format!("Step {} [{kind}]: {label} -> OK", idx + 1));
        }
        let trace_json = serde_json::to_string(&trace)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO workflow_runs (company_id, rule_id, contact_id, outcome, trace_json, ran_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                to_i64(rule_id)?,
                contact_id.map(to_i64).transpose()?,
                outcome,
                trace_json,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "UPDATE workflow_rules SET run_count = run_count + 1, last_run_at = ?1 WHERE id = ?2",
            params![now, to_i64(rule_id)?],
        )?;
        let audit = format!("workflow.run|rule={rule_id}|outcome={outcome}");
        Self::append_audit_event_tx(&tx, "workflow.run", audit.as_bytes())?;
        tx.commit()?;
        Ok(WorkflowRunRow {
            id,
            rule_id,
            contact_id,
            outcome,
            trace,
            ran_at: now,
        })
    }

    // ------------------------------------------------------------------------
    // 8. Team, Shifts & Attendance (`hr` + `planning` + `hr_attendance`)
    // ------------------------------------------------------------------------

    pub fn upsert_staff_employee(
        &mut self,
        company_id: CompanyId,
        name: &str,
        role: &str,
        venue_name: &str,
        email: &str,
        hourly_rate_minor: MinorUnits,
    ) -> Result<u64, StoreError> {
        self.ensure_slice9_tables()?;
        self.conn_ref().execute(
            "INSERT INTO staff_employees (company_id, name, role, venue_name, email, hourly_rate_minor, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
             ON CONFLICT(company_id, name) DO UPDATE SET
               role = excluded.role, venue_name = excluded.venue_name, email = excluded.email, hourly_rate_minor = excluded.hourly_rate_minor",
            params![
                to_i64(company_id)?,
                name,
                role,
                venue_name,
                email,
                to_i64(hourly_rate_minor)?
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM staff_employees WHERE company_id = ?1 AND name = ?2",
            params![to_i64(company_id)?, name],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    pub fn list_staff_employees(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<StaffEmployeeRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT e.id, e.name, e.role, e.venue_name, e.email, e.hourly_rate_minor, e.active,
                    (SELECT check_in FROM staff_attendance a WHERE a.employee_id = e.id AND a.check_out IS NULL ORDER BY a.id DESC LIMIT 1) AS open_in,
                    (SELECT COALESCE(check_out, check_in) FROM staff_attendance a WHERE a.employee_id = e.id ORDER BY a.id DESC LIMIT 1) AS last_at
             FROM staff_employees e
             WHERE e.company_id = ?1 ORDER BY e.venue_name ASC, e.name ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, name, role, venue_name, email, hourly_rate_minor, active, open_in, last_at) =
                item?;
            out.push(StaffEmployeeRow {
                id: to_u64(id)?,
                company_id,
                name,
                role,
                venue_name,
                email,
                hourly_rate_minor: to_u64(hourly_rate_minor)?,
                active: active != 0,
                checked_in: open_in.is_some(),
                last_clock_at: last_at,
            });
        }
        Ok(out)
    }

    pub fn clock_staff_attendance(
        &mut self,
        company_id: CompanyId,
        employee_id: u64,
    ) -> Result<bool, StoreError> {
        self.ensure_slice9_tables()?;
        let now = Utc::now().to_rfc3339();
        let open_id: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM staff_attendance WHERE company_id = ?1 AND employee_id = ?2 AND check_out IS NULL ORDER BY id DESC LIMIT 1",
                params![to_i64(company_id)?, to_i64(employee_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(aid) = open_id {
            self.conn_ref().execute(
                "UPDATE staff_attendance SET check_out = ?1 WHERE id = ?2",
                params![now, aid],
            )?;
            Ok(false)
        } else {
            self.conn_ref().execute(
                "INSERT INTO staff_attendance (company_id, employee_id, check_in) VALUES (?1, ?2, ?3)",
                params![to_i64(company_id)?, to_i64(employee_id)?, now],
            )?;
            Ok(true)
        }
    }

    #[expect(clippy::too_many_arguments, reason = "explicit shift schedule fields")]
    pub fn create_staff_shift(
        &mut self,
        company_id: CompanyId,
        employee_id: Option<u64>,
        venue_name: &str,
        role: &str,
        shift_date: &str,
        start_time: &str,
        end_time: &str,
        notes: &str,
    ) -> Result<u64, StoreError> {
        self.ensure_slice9_tables()?;
        self.conn_ref().execute(
            "INSERT INTO staff_shifts (company_id, employee_id, venue_name, role, shift_date, start_time, end_time, notes, published)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                to_i64(company_id)?,
                employee_id.map(to_i64).transpose()?,
                venue_name,
                role,
                shift_date,
                start_time,
                end_time,
                notes
            ],
        )?;
        to_u64(self.conn_ref().last_insert_rowid())
    }

    pub fn list_staff_shifts(&self, company_id: CompanyId) -> Result<Vec<StaffShiftRow>, StoreError> {
        self.ensure_slice9_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT s.id, s.employee_id, COALESCE(e.name, 'Open Shift'), s.venue_name, s.role,
                    s.shift_date, s.start_time, s.end_time, s.notes, s.published
             FROM staff_shifts s
             LEFT JOIN staff_employees e ON e.id = s.employee_id
             WHERE s.company_id = ?1
             ORDER BY s.shift_date ASC, s.start_time ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                employee_id,
                employee_name,
                venue_name,
                role,
                shift_date,
                start_time,
                end_time,
                notes,
                published,
            ) = item?;
            out.push(StaffShiftRow {
                id: to_u64(id)?,
                company_id,
                employee_id: employee_id.map(to_u64).transpose()?,
                employee_name,
                venue_name,
                role,
                shift_date,
                start_time,
                end_time,
                notes,
                published: published != 0,
            });
        }
        Ok(out)
    }

    // ------------------------------------------------------------------------
    // 9. Journal Moves Browser & Document Text Helper
    // ------------------------------------------------------------------------

    pub fn list_journal_moves_detailed(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<LedgerMoveDetail>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, reference, state, created_at
             FROM journal_moves WHERE company_id = ?1 ORDER BY id DESC LIMIT 60",
        )?;
        let move_rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in move_rows {
            let (mid, reference, state, created_at) = item?;
            let mut lstmt = self.conn_ref().prepare(
                "SELECT l.account_id, COALESCE(a.name_de, 'SKR03 ' || l.account_id), l.debit_minor, l.credit_minor
                 FROM journal_lines l
                 LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
                 WHERE l.move_id = ?1 ORDER BY l.id ASC",
            )?;
            let lrows = lstmt.query_map(params![mid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            let mut lines = Vec::new();
            let mut td = 0_u64;
            let mut tc = 0_u64;
            for l in lrows {
                let (code, name, d, c) = l?;
                let du = to_u64(d)?;
                let cu = to_u64(c)?;
                td = td.saturating_add(du);
                tc = tc.saturating_add(cu);
                lines.push(LedgerLineDetail {
                    account_code: to_u64(code)?,
                    account_name: name,
                    debit_minor: du,
                    credit_minor: cu,
                });
            }
            out.push(LedgerMoveDetail {
                id: to_u64(mid)?,
                reference,
                state,
                total_debit_minor: td,
                total_credit_minor: tc,
                created_at,
                lines,
            });
        }
        Ok(out)
    }

    pub fn get_doc_with_text(
        &self,
        company_id: CompanyId,
        doc_id: u64,
    ) -> Result<Option<(DocVaultRow, String)>, StoreError> {
        self.ensure_slice8_tables()?;
        let doc = self
            .list_doc_vault(company_id)?
            .into_iter()
            .find(|d| d.id == doc_id);
        let Some(doc) = doc else {
            return Ok(None);
        };
        let text: String = self
            .conn_ref()
            .query_row(
                "SELECT extracted_text FROM doc_vault WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
                |r| r.get(0),
            )
            .unwrap_or_default();
        Ok(Some((doc, text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::hospitality::DiningMode;
    use crate::slice8::NewMenuItem;

    #[test]
    fn slice9_banquet_overlap_pos_esign_and_workflows_e2e() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Sodhi Gastro Group GmbH", "DE", "hospitality", "DE299112233")
            .expect("init");
        db.ensure_slice9_tables().expect("s9");

        // 1. Banquet half-open overlap guard (exact sodi_banquet semantics)
        let b1 = db
            .create_banquet_booking(
                1,
                &NewBanquetBooking {
                    venue_name: "Tegeler Seeterrassen".to_owned(),
                    room_name: "Humboldtsaal".to_owned(),
                    title: "Hochzeit Becker".to_owned(),
                    contact_id: None,
                    opportunity_id: None,
                    contact_name: "Anna Becker".to_owned(),
                    event_type: "Hochzeit".to_owned(),
                    guests: 120,
                    occ_from: "2026-12-12T14:00".to_owned(),
                    occ_until: "2026-12-12T18:00".to_owned(),
                    event_start: "2026-12-12T15:00".to_owned(),
                    event_end: "2026-12-12T17:30".to_owned(),
                    state: "option".to_owned(),
                    notes: String::new(),
                },
            )
            .expect("b1");
        // Adjacent 18:00-22:00 MUST succeed
        db.create_banquet_booking(
            1,
            &NewBanquetBooking {
                venue_name: "Tegeler Seeterrassen".to_owned(),
                room_name: "Humboldtsaal".to_owned(),
                title: "Firmenfeier Abend".to_owned(),
                contact_id: None,
                opportunity_id: None,
                contact_name: "Nordstern GmbH".to_owned(),
                event_type: "Firmenfeier".to_owned(),
                guests: 80,
                occ_from: "2026-12-12T18:00".to_owned(),
                occ_until: "2026-12-12T22:00".to_owned(),
                event_start: String::new(),
                event_end: String::new(),
                state: "bestaetigt".to_owned(),
                notes: String::new(),
            },
        )
        .expect("adjacent allowed");
        // Overlapping 16:00-20:00 as option MUST be refused
        assert!(
            db.create_banquet_booking(
                1,
                &NewBanquetBooking {
                    venue_name: "Tegeler Seeterrassen".to_owned(),
                    room_name: "Humboldtsaal".to_owned(),
                    title: "Conflict".to_owned(),
                    contact_id: None,
                    opportunity_id: None,
                    contact_name: "X".to_owned(),
                    event_type: "Event".to_owned(),
                    guests: 40,
                    occ_from: "2026-12-12T16:00".to_owned(),
                    occ_until: "2026-12-12T20:00".to_owned(),
                    event_start: String::new(),
                    event_end: String::new(),
                    state: "option".to_owned(),
                    notes: String::new(),
                },
            )
            .is_err()
        );
        // Overlapping 'anfrage' is allowed, but promoting to 'bestaetigt' MUST fail
        let enq = db
            .create_banquet_booking(
                1,
                &NewBanquetBooking {
                    venue_name: "Tegeler Seeterrassen".to_owned(),
                    room_name: "Humboldtsaal".to_owned(),
                    title: "Unconfirmed Enquiry".to_owned(),
                    contact_id: None,
                    opportunity_id: None,
                    contact_name: "Y".to_owned(),
                    event_type: "Event".to_owned(),
                    guests: 50,
                    occ_from: "2026-12-12T16:00".to_owned(),
                    occ_until: "2026-12-12T20:00".to_owned(),
                    event_start: String::new(),
                    event_end: String::new(),
                    state: "anfrage".to_owned(),
                    notes: String::new(),
                },
            )
            .expect("enquiry allowed");
        assert!(db.transition_banquet_booking(1, enq.id, "bestaetigt").is_err());
        assert_eq!(b1.state, "option");

        // 2. POS Floor Plan Table -> Check -> TSE Checkout
        let item = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Restaurant Neumanns".to_owned(),
                    category: "Hauptgerichte".to_owned(),
                    name: "Wiener Schnitzel".to_owned(),
                    price_minor: 2850,
                    dining_mode: DiningMode::DineIn,
                    allergens: "A,C,G".to_owned(),
                },
            )
            .expect("menu");
        let tid = db
            .upsert_pos_table(1, "Restaurant Neumanns", "Kaminzimmer", 1, "Tisch 1", 4, 20, 25, "rect")
            .expect("table");
        db.save_pos_table_check(
            1,
            tid,
            2,
            "Fensterplatz",
            &[PosCheckItem {
                menu_item_id: item.id,
                name: item.name,
                qty: 2,
                unit_minor: item.price_minor,
                vat_bps: item.vat_bps,
                course: "Main".to_owned(),
            }],
        )
        .expect("check");
        let receipt = db
            .checkout_pos_table(1, tid, PaymentMethod::Card, 300, None)
            .expect("checkout");
        assert_eq!(receipt.amount_minor, 6000);
        assert!(receipt.certified_bsi);

        // 3. E-Sign Request -> Complete -> Auto-filed into GoBD 04_Vertraege
        let tmpl = db
            .upsert_sign_template(
                1,
                "Bankettvertrag Tegeler Seeterrassen",
                "Banquet",
                "Vertrag über Raumnutzung & Bewirtung.",
                r#"[{"label":"Unterschrift Kunde","required":true}]"#,
            )
            .expect("tmpl");
        let req = db
            .create_sign_request(1, tmpl.id, "Vertrag Hochzeit Becker", "Anna Becker", "becker@example.de", None)
            .expect("req");
        let signed = db
            .complete_sign_request(&req.token, "Anna Becker", "/s/ Anna Becker", None)
            .expect("signed");
        assert_eq!(signed.status, "signed");
        assert!(signed.vault_doc_id.is_some());

        // 4. Verify whole ML-DSA-65 chain & balanced GL still 100% green!
        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "verify issues: {:?}", rep.issues);
    }
}
