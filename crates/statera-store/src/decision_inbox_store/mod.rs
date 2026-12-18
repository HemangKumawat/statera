//! Tenant-isolated decision inbox for the Ring-1 `decision-inbox` plugin.
//!
//! Floors, lanes, and auto-rule gates come from the decision-inbox kernel.
//! Taste rules are stored on the person, never on actor `0`.

#![forbid(unsafe_code)]

mod items;
mod rules;
mod verdicts;

pub use items::{ProposeDecisionInput, ProposeMarks};
pub use verdicts::DecideInput;

use chrono::{Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::decision_inbox::{
    DecisionItem, DraftVerb, InboxPack, SafetyFloor, UndoClass, autos_armed, fnv1a_nonzero,
};

use crate::db::{StateraDb, StoreError, to_i64};

const ITEM_COLS: &str = "id, company_id, actor_id, source_kind, dedupe_key, floor, undo_class, \
draft_verb, urgency_bp, impact_bp, confidence_bp, requester_key, requester_rank, topic_key, \
topic_rank, payload_hash, key_hash, specificity, has_inverse, t1_marked, art9_marked, title, why, \
consequence, draft_json, rollback_text, pack, status, due_at, deferred_until, expires_at, \
quiet_reason, created_at, updated_at";

const LEAN_THEOREMS: u32 = 42;
pub(super) const STALE_CARD: &str = "Card changed since opened — refresh and review before acting";
pub(super) const DEFAULT_ROLLBACK: &str = "This action cannot be undone from here.";

#[derive(Debug, Clone, Default)]
pub(super) struct ItemRow {
    pub id: i64,
    pub company_id: i64,
    pub actor_id: i64,
    pub source_kind: String,
    pub dedupe_key: String,
    pub floor: String,
    pub undo_class: String,
    pub draft_verb: String,
    pub urgency_bp: i64,
    pub impact_bp: i64,
    pub confidence_bp: i64,
    pub requester_key: String,
    pub requester_rank: i64,
    pub topic_key: String,
    pub topic_rank: i64,
    pub payload_hash: String,
    pub key_hash: String,
    pub specificity: i64,
    pub has_inverse: bool,
    pub t1_marked: bool,
    pub art9_marked: bool,
    pub title: String,
    pub why: String,
    pub consequence: String,
    pub draft_json: String,
    pub rollback_text: String,
    pub pack: String,
    pub status: String,
    pub due_at: String,
    pub deferred_until: String,
    pub expires_at: String,
    pub quiet_reason: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug)]
pub(super) struct HashParts<'a> {
    pub source: &'a str,
    pub verb: &'a str,
    pub floor: &'a str,
    pub undo: &'a str,
    pub title: &'a str,
    pub why: &'a str,
    pub consequence: &'a str,
    pub draft_json: &'a str,
    pub t1: bool,
    pub art9: bool,
    pub has_inverse: bool,
    pub requester: &'a str,
    pub topic: &'a str,
}

pub(super) fn now_rfc() -> String {
    Utc::now().to_rfc3339()
}

pub(super) fn rfc_plus_hours(hours: i64) -> String {
    (Utc::now() + Duration::hours(hours)).to_rfc3339()
}

pub(super) fn rfc_plus_days(days: i64) -> String {
    (Utc::now() + Duration::days(days)).to_rfc3339()
}

pub(super) fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "approved" | "edited" | "rejected" | "delegated" | "auto"
    )
}

pub(super) fn nz_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

pub(super) fn clamp_u16(v: i64) -> u16 {
    if v <= 0 {
        0
    } else {
        u16::try_from(v).unwrap_or(u16::MAX)
    }
}

pub(super) fn clamp_u8(v: i64) -> u8 {
    if v <= 0 {
        0
    } else {
        u8::try_from(v).unwrap_or(u8::MAX)
    }
}

pub(super) fn parse_hash(raw: &str) -> u64 {
    raw.trim().parse::<u64>().unwrap_or(0)
}

pub(super) fn payload_hash(parts: &HashParts<'_>) -> String {
    let t1 = if parts.t1 { "1" } else { "0" };
    let art9 = if parts.art9 { "1" } else { "0" };
    let inverse = if parts.has_inverse { "1" } else { "0" };
    fnv1a_nonzero(&[
        parts.source,
        parts.verb,
        parts.floor,
        parts.undo,
        parts.title,
        parts.why,
        parts.consequence,
        parts.draft_json,
        t1,
        art9,
        inverse,
        parts.requester,
        parts.topic,
    ])
    .to_string()
}

pub(super) fn canonical_json(raw: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("{}".to_owned());
    }
    let value: Value = serde_json::from_str(trimmed)?;
    Ok(value.to_string())
}

pub(super) fn require_text<'a>(value: &'a str, label: &str) -> Result<&'a str, StoreError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(StoreError::Conflict(format!("{label} is required")));
    }
    if trimmed.chars().count() > 8_000 {
        return Err(StoreError::Conflict(format!(
            "{label} exceeds 8000 characters"
        )));
    }
    Ok(trimmed)
}

pub(super) fn require_person(actor_id: u64) -> Result<i64, StoreError> {
    if actor_id == 0 {
        return Err(StoreError::Forbidden(
            "Taste rules belong to a person, not the shared inbox".to_owned(),
        ));
    }
    to_i64(actor_id)
}

pub(super) fn active_pack(db: &StateraDb, company_id: CompanyId) -> Result<InboxPack, StoreError> {
    let overview = db.list_company_modules(company_id)?;
    let profile = overview.active_profile.unwrap_or_default();
    Ok(InboxPack::from_profile_id(&profile))
}

fn select_sql(tail: &str) -> String {
    format!("SELECT {ITEM_COLS} FROM inbox_items WHERE {tail}")
}

fn map_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<ItemRow> {
    Ok(ItemRow {
        id: row.get(0)?,
        company_id: row.get(1)?,
        actor_id: row.get(2)?,
        source_kind: row.get(3)?,
        dedupe_key: row.get(4)?,
        floor: row.get(5)?,
        undo_class: row.get(6)?,
        draft_verb: row.get(7)?,
        urgency_bp: row.get(8)?,
        impact_bp: row.get(9)?,
        confidence_bp: row.get(10)?,
        requester_key: row.get(11)?,
        requester_rank: row.get(12)?,
        topic_key: row.get(13)?,
        topic_rank: row.get(14)?,
        payload_hash: row.get(15)?,
        key_hash: row.get(16)?,
        specificity: row.get(17)?,
        has_inverse: row.get::<_, i64>(18)? != 0,
        t1_marked: row.get::<_, i64>(19)? != 0,
        art9_marked: row.get::<_, i64>(20)? != 0,
        title: row.get(21)?,
        why: row.get(22)?,
        consequence: row.get(23)?,
        draft_json: row.get(24)?,
        rollback_text: row.get(25)?,
        pack: row.get(26)?,
        status: row.get(27)?,
        due_at: row.get(28)?,
        deferred_until: row.get(29)?,
        expires_at: row.get(30)?,
        quiet_reason: row.get(31)?,
        created_at: row.get(32)?,
        updated_at: row.get(33)?,
    })
}

pub(super) fn to_core(row: &ItemRow) -> DecisionItem {
    DecisionItem {
        company_id: nz_u64(row.company_id),
        actor_id: nz_u64(row.actor_id),
        floor: SafetyFloor::parse_strict(&row.floor),
        undo: UndoClass::parse_strict(&row.undo_class),
        confidence_bp: clamp_u16(row.confidence_bp),
        urgency_bp: clamp_u16(row.urgency_bp),
        payload_hash: parse_hash(&row.payload_hash),
        key_hash: parse_hash(&row.key_hash),
        t1_marked: row.t1_marked,
        art9_marked: row.art9_marked,
        has_inverse: row.has_inverse,
        draft: DraftVerb::parse_strict(&row.draft_verb),
    }
}

fn collect(
    conn: &Connection,
    sql: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<ItemRow>, StoreError> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, map_item)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(super) fn load_visible(
    conn: &Connection,
    company: i64,
    actor: i64,
    item_id: i64,
) -> Result<ItemRow, StoreError> {
    let sql = select_sql("company_id = ?1 AND id = ?2 AND actor_id IN (0, ?3)");
    conn.query_row(&sql, params![company, item_id, actor], map_item)
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("decision {item_id}")))
}

pub(super) fn load_by_dedupe(
    conn: &Connection,
    company: i64,
    actor: i64,
    dedupe: &str,
) -> Result<Option<ItemRow>, StoreError> {
    let sql = select_sql("company_id = ?1 AND actor_id = ?2 AND dedupe_key = ?3");
    Ok(conn
        .query_row(&sql, params![company, actor, dedupe], map_item)
        .optional()?)
}

impl StateraDb {
    /// Open, snoozed, and recent cards for one person, plus that person's taste rules.
    pub fn di_get_inbox(&self, company_id: CompanyId, actor_id: u64) -> Result<Value, StoreError> {
        let company_i = to_i64(company_id)?;
        let actor_i = to_i64(actor_id)?;
        let pack = active_pack(self, company_id)?;
        let now = now_rfc();
        let conn = self.conn_ref();
        let live = collect(
            conn,
            &select_sql(
                "company_id = ?1 AND actor_id IN (0, ?2) AND status IN ('open', 'deferred', 'auto')",
            ),
            params![company_i, actor_i],
        )?;
        let resolved_rows = collect(
            conn,
            &select_sql(
                "company_id = ?1 AND actor_id IN (0, ?2) AND status IN \
                 ('approved', 'edited', 'rejected', 'delegated') ORDER BY id DESC LIMIT 25",
            ),
            params![company_i, actor_i],
        )?;
        let taste_rules = rules::load_rules(conn, company_i, actor_i)?;
        let surprise = rules::surprise_bp(conn, company_i, actor_i)?;
        let external_send_until = rules::external_until(conn, company_i, actor_i)?;
        let lanes = rules::lanes_of(&live, &now);
        let resolved: Vec<Value> = resolved_rows
            .iter()
            .map(|row| rules::card_value(row, &now))
            .collect();
        Ok(json!({
            "pack": pack.as_str(),
            "autos_armed": autos_armed(surprise),
            "surprise_bp": surprise,
            "external_send_until": external_send_until,
            "lean_theorems": LEAN_THEOREMS,
            "counts": {
                "now": lanes.now.len(),
                "glance": lanes.glance.len(),
                "quiet": lanes.quiet.len(),
                "resolved": resolved.len(),
                "rules": taste_rules.len(),
            },
            "now": lanes.now,
            "glance": lanes.glance,
            "quiet": lanes.quiet,
            "resolved": resolved,
            "taste_rules": taste_rules,
        }))
    }
}
