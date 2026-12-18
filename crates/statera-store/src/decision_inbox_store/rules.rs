//! Taste rules, card rows, and lane placement.
//!
//! Lane placement sits with the rule reads.

#![forbid(unsafe_code)]

use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::decision_inbox::{
    DecisionItem, DecisionVerdict, RuleBand, SafetyFloor, TasteRule, delegable, floor_of, is_stale,
    lane, rule_may_auto, score,
};

use super::{
    ItemRow, clamp_u8, clamp_u16, now_rfc, nz_u64, parse_hash, require_person, rfc_plus_days,
    to_core,
};
use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug)]
pub(super) struct InboxLanes {
    pub now: Vec<Value>,
    pub glance: Vec<Value>,
    pub quiet: Vec<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bucket {
    Lane0,
    Lane1,
    Glance,
    Quiet,
}

struct Ranked {
    bucket: Bucket,
    severity: u8,
    score: u32,
    due_key: String,
    deferred: String,
    id: i64,
    card: Value,
}

fn rank_nudge(rank: i64) -> (u32, u32) {
    let delta = rank.saturating_sub(50);
    let steps = u32::try_from(delta.unsigned_abs()).unwrap_or(u32::MAX);
    let mag = steps.saturating_mul(40);
    if delta > 0 { (mag, 0) } else { (0, mag) }
}

fn card_score(row: &ItemRow, core: &DecisionItem) -> u32 {
    let urgency = u32::from(core.urgency_bp);
    let impact = u32::from(clamp_u16(row.impact_bp));
    let base = urgency.saturating_mul(impact) / 10_000;
    let (up_req, down_req) = rank_nudge(row.requester_rank);
    let (up_topic, down_topic) = rank_nudge(row.topic_rank);
    let open = matches!(floor_of(core), SafetyFloor::Open);
    score(
        base,
        up_req.saturating_add(up_topic),
        down_req.saturating_add(down_topic),
        open,
    )
}

fn draft_value(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

#[rustfmt::skip]
pub(super) fn card_value(row: &ItemRow, now: &str) -> Value {
    let core = to_core(row);
    let floor = floor_of(&core);
    let overdue = !row.due_at.is_empty() && row.due_at.as_str() < now;
    json!({
        "id": row.id, "company_id": row.company_id, "actor_id": row.actor_id,
        "source_kind": row.source_kind, "dedupe_key": row.dedupe_key, "floor": row.floor,
        "floor_of": floor.as_str(), "undo_class": row.undo_class, "draft_verb": row.draft_verb,
        "urgency_bp": row.urgency_bp, "impact_bp": row.impact_bp, "confidence_bp": row.confidence_bp,
        "requester_key": row.requester_key, "requester_rank": row.requester_rank,
        "topic_key": row.topic_key, "topic_rank": row.topic_rank, "payload_hash": row.payload_hash,
        "key_hash": row.key_hash, "specificity": row.specificity, "has_inverse": row.has_inverse,
        "t1_marked": row.t1_marked, "art9_marked": row.art9_marked, "title": row.title,
        "why": row.why, "consequence": row.consequence, "draft_json": draft_value(&row.draft_json),
        "rollback_text": row.rollback_text, "pack": row.pack, "status": row.status,
        "due_at": row.due_at, "deferred_until": row.deferred_until, "expires_at": row.expires_at,
        "quiet_reason": row.quiet_reason, "delegable": delegable(&core), "lane": lane(&core, overdue),
        "score": card_score(row, &core), "overdue": overdue, "severity_rank": floor.severity_rank(),
        "created_at": row.created_at, "updated_at": row.updated_at,
    })
}

#[rustfmt::skip]
fn place(row: &ItemRow, now: &str) -> Ranked {
    let core = to_core(row);
    let floor = floor_of(&core);
    let open = matches!(floor, SafetyFloor::Open);
    let overdue = !row.due_at.is_empty() && row.due_at.as_str() < now;
    let snoozed = row.status == "deferred" && row.deferred_until.as_str() > now;
    let auto_quiet = row.status == "auto" && !row.quiet_reason.trim().is_empty();
    let bucket = if open && (snoozed || auto_quiet) {
        Bucket::Quiet
    } else if !open {
        Bucket::Lane0
    } else if lane(&core, overdue) == 1 {
        Bucket::Lane1
    } else {
        Bucket::Glance
    };
    let due_key = if row.due_at.is_empty() { "9999-12-31T23:59:59Z" } else { row.due_at.as_str() };
    Ranked {
        bucket, severity: floor.severity_rank(), score: card_score(row, &core),
        due_key: due_key.to_owned(), deferred: row.deferred_until.clone(), id: row.id,
        card: card_value(row, now),
    }
}

#[rustfmt::skip]
fn by_lane0(a: &Ranked, b: &Ranked) -> Ordering {
    b.severity.cmp(&a.severity).then_with(|| a.due_key.cmp(&b.due_key)).then_with(|| a.id.cmp(&b.id))
}

#[rustfmt::skip]
fn by_score(a: &Ranked, b: &Ranked) -> Ordering {
    b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id))
}

#[rustfmt::skip]
fn by_quiet(a: &Ranked, b: &Ranked) -> Ordering {
    a.deferred.cmp(&b.deferred).then_with(|| a.id.cmp(&b.id))
}

fn cards(mut rows: Vec<Ranked>, order: fn(&Ranked, &Ranked) -> Ordering) -> Vec<Value> {
    rows.sort_by(order);
    rows.into_iter().map(|row| row.card).collect()
}

pub(super) fn lanes_of(rows: &[ItemRow], now: &str) -> InboxLanes {
    let mut lane0 = Vec::new();
    let mut lane1 = Vec::new();
    let mut glance = Vec::new();
    let mut quiet = Vec::new();
    for row in rows {
        let placed = place(row, now);
        match placed.bucket {
            Bucket::Quiet => quiet.push(placed),
            Bucket::Lane0 => lane0.push(placed),
            Bucket::Lane1 => lane1.push(placed),
            Bucket::Glance => glance.push(placed),
        }
    }
    let mut now_cards = cards(lane0, by_lane0);
    now_cards.extend(cards(lane1, by_score));
    InboxLanes {
        now: now_cards,
        glance: cards(glance, by_score),
        quiet: cards(quiet, by_quiet),
    }
}

#[rustfmt::skip]
fn unix_rfc(rfc: &str) -> u64 {
    DateTime::parse_from_rfc3339(rfc).ok().and_then(|dt| u64::try_from(dt.timestamp()).ok()).unwrap_or(0)
}

fn unix_now() -> u64 {
    u64::try_from(Utc::now().timestamp()).unwrap_or(0)
}

fn nz_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

#[rustfmt::skip]
fn map_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?; let company: i64 = row.get(1)?; let actor: i64 = row.get(2)?;
    let source: String = row.get(3)?; let verb: String = row.get(4)?;
    let requester: String = row.get(5)?; let topic: String = row.get(6)?;
    let match_hash: String = row.get(7)?; let specificity: i64 = row.get(8)?;
    let floor_raw: String = row.get(9)?; let band_raw: String = row.get(10)?;
    let action_raw: String = row.get(11)?; let sentence: String = row.get(12)?;
    let support: i64 = row.get(13)?; let contradict: i64 = row.get(14)?;
    let applies: i64 = row.get(15)?; let max_applies: i64 = row.get(16)?;
    let born: i64 = row.get(17)?; let quarantined: i64 = row.get(18)?;
    let reason: String = row.get(19)?; let expires: String = row.get(20)?;
    let created: String = row.get(21)?; let updated: String = row.get(22)?;
    let now = unix_now();
    let rule = TasteRule {
        company_id: nz_u64(company), actor_id: nz_u64(actor),
        floor_at_learn: SafetyFloor::parse_strict(&floor_raw),
        band: RuleBand::parse_strict(&band_raw),
        action: DecisionVerdict::parse_opt(&action_raw).unwrap_or(DecisionVerdict::Defer),
        specificity: clamp_u8(specificity), support: nz_u32(support), contradict: nz_u32(contradict),
        applies: nz_u32(applies), max_applies: nz_u32(max_applies),
        born_from_auto: born != 0, quarantined: quarantined != 0,
        match_hash: parse_hash(&match_hash), expires_at: unix_rfc(&expires),
    };
    let may_auto = rule_may_auto(&rule, now);
    let stale = is_stale(&rule, now);
    Ok(json!({
        "id": id, "company_id": company, "actor_id": actor, "source_kind": source,
        "draft_verb": verb, "requester_key": requester, "topic_key": topic,
        "match_hash": match_hash, "specificity": specificity, "floor_at_learn": floor_raw,
        "band": band_raw, "action": action_raw, "rule_sentence": sentence,
        "support": support, "contradict": contradict, "applies": applies, "max_applies": max_applies,
        "born_from_auto": born != 0, "quarantined": quarantined != 0, "quarantine_reason": reason,
        "expires_at": expires, "created_at": created, "updated_at": updated,
        "may_auto": may_auto, "stale": stale,
    }))
}

const RULE_SQL: &str = "SELECT id, company_id, actor_id, source_kind, draft_verb, requester_key, topic_key, match_hash, specificity, floor_at_learn, band, action, rule_sentence, support, contradict, applies, max_applies, born_from_auto, quarantined, quarantine_reason, expires_at, created_at, updated_at FROM inbox_taste_rules WHERE company_id=?1 AND actor_id=?2 ORDER BY id DESC";

#[rustfmt::skip]
pub(super) fn load_rules(conn: &Connection, company: i64, actor: i64) -> Result<Vec<Value>, StoreError> {
    if actor == 0 { return Ok(Vec::new()); }
    let mut stmt = conn.prepare(RULE_SQL)?;
    Ok(stmt.query_map(params![company, actor], map_rule)?.collect::<Result<Vec<_>, _>>()?)
}

const AUTO_TOTAL_SQL: &str =
    "SELECT COUNT(*) FROM inbox_verdicts WHERE company_id=?1 AND actor_id=?2 AND was_auto=1";

const AUTO_CONTRADICT_SQL: &str = "SELECT COUNT(*) FROM inbox_verdicts a WHERE a.company_id=?1 AND a.actor_id=?2 AND a.was_auto=1 AND EXISTS (SELECT 1 FROM inbox_verdicts b WHERE b.company_id=a.company_id AND b.item_id=a.item_id AND b.actor_id=a.actor_id AND b.was_auto=0 AND b.id>a.id AND b.verdict IN ('approve_edit','reject'))";

fn count_at(conn: &Connection, sql: &str, company: i64, actor: i64) -> Result<i64, StoreError> {
    Ok(conn.query_row(sql, params![company, actor], |row| row.get(0))?)
}

pub(super) fn surprise_bp(conn: &Connection, company: i64, actor: i64) -> Result<u16, StoreError> {
    if actor == 0 {
        return Ok(0);
    }
    let total = count_at(conn, AUTO_TOTAL_SQL, company, actor)?;
    if total <= 0 {
        return Ok(0);
    }
    let contradicted = count_at(conn, AUTO_CONTRADICT_SQL, company, actor)?;
    let bp = i128::from(contradicted).saturating_mul(10_000) / i128::from(total);
    Ok(u16::try_from(bp).unwrap_or(u16::MAX))
}

const SWITCH_SQL: &str =
    "SELECT external_send_until FROM inbox_owner_switches WHERE company_id=?1 AND actor_id=?2";

#[rustfmt::skip]
pub(super) fn external_until(conn: &Connection, company: i64, actor: i64) -> Result<u64, StoreError> {
    let raw: Option<i64> = conn.query_row(SWITCH_SQL, params![company, actor], |row| row.get(0)).optional()?;
    Ok(raw.map_or(0, nz_u64))
}

#[rustfmt::skip]
fn rule_sentence(row: &ItemRow) -> String {
    let who = if row.requester_key.trim().is_empty() { "someone" } else { row.requester_key.as_str() };
    let topic = if row.topic_key.trim().is_empty() { "this topic" } else { row.topic_key.as_str() };
    let verb = row.draft_verb.replace('_', " ");
    let source = row.source_kind.replace('_', " ");
    format!("When {who} asks to {verb} a {source} about {topic}, approve it. Learned from \"{}\".", row.title)
}

const LIVE_RULE_SQL: &str = "SELECT id FROM inbox_taste_rules WHERE company_id=?1 AND actor_id=?2 AND match_hash=?3 AND quarantined=0 AND contradict=0 ORDER BY id DESC LIMIT 1";

const LEARN_UPDATE_SQL: &str = "UPDATE inbox_taste_rules SET band='auto', born_from_auto=0, expires_at=?1, max_applies=20, support=support+1, applies=0, floor_at_learn=?2, action='approve', rule_sentence=?3, specificity=?4, updated_at=?5, source_kind=?6, draft_verb=?7, requester_key=?8, topic_key=?9 WHERE id=?10 AND company_id=?11 AND actor_id=?12";

const LEARN_INSERT_SQL: &str = "INSERT INTO inbox_taste_rules (company_id, actor_id, source_kind, draft_verb, requester_key, topic_key, match_hash, specificity, floor_at_learn, band, action, rule_sentence, support, contradict, applies, max_applies, born_from_auto, quarantined, quarantine_reason, expires_at, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'auto','approve',?10,1,0,0,20,0,0,'',?11,?12,?12)";

fn shape_owned(actor: i64, key_hash: &str) -> bool {
    actor != 0 && !key_hash.is_empty() && key_hash != "0"
}

#[rustfmt::skip]
pub(super) fn learn_rule(
    conn: &Connection, company: i64, actor: i64, row: &ItemRow, floor_label: &str, now: &str,
) -> Result<i64, StoreError> {
    if actor == 0 {
        return Err(StoreError::Forbidden("Taste rules belong to a person, not the shared inbox".to_owned()));
    }
    if row.key_hash.is_empty() || row.key_hash == "0" {
        return Err(StoreError::Forbidden("A shape needs a requester or a topic before it can become a rule".to_owned()));
    }
    let sentence = rule_sentence(row);
    let expires = rfc_plus_days(30);
    let existing: Option<i64> = conn
        .query_row(LIVE_RULE_SQL, params![company, actor, row.key_hash], |r| r.get(0))
        .optional()?;
    if let Some(id) = existing {
        conn.execute(LEARN_UPDATE_SQL, params![
            expires, floor_label, sentence, row.specificity, now, row.source_kind, row.draft_verb,
            row.requester_key, row.topic_key, id, company, actor,
        ])?;
        return Ok(id);
    }
    conn.execute(LEARN_INSERT_SQL, params![
        company, actor, row.source_kind, row.draft_verb, row.requester_key, row.topic_key,
        row.key_hash, row.specificity, floor_label, sentence, expires, now,
    ])?;
    Ok(conn.last_insert_rowid())
}

const BUMP_SQL: &str = "UPDATE inbox_taste_rules SET support=support+1, updated_at=?4 WHERE company_id=?1 AND actor_id=?2 AND match_hash=?3";
const CONTRADICT_SQL: &str = "UPDATE inbox_taste_rules SET contradict=contradict+1, band='prompt', updated_at=?4 WHERE company_id=?1 AND actor_id=?2 AND match_hash=?3";
const BAND_SQL: &str =
    "SELECT band FROM inbox_taste_rules WHERE id=?1 AND company_id=?2 AND actor_id=?3";

#[rustfmt::skip]
pub(super) fn bump_support(conn: &Connection, company: i64, actor: i64, key_hash: &str, now: &str) -> Result<(), StoreError> {
    if !shape_owned(actor, key_hash) { return Ok(()); }
    conn.execute(BUMP_SQL, params![company, actor, key_hash, now])?;
    Ok(())
}

#[rustfmt::skip]
pub(super) fn contradict_rules(conn: &Connection, company: i64, actor: i64, key_hash: &str, now: &str) -> Result<(), StoreError> {
    if !shape_owned(actor, key_hash) { return Ok(()); }
    conn.execute(CONTRADICT_SQL, params![company, actor, key_hash, now])?;
    Ok(())
}

#[rustfmt::skip]
fn rule_band(conn: &Connection, company: i64, actor: i64, id: i64) -> Result<String, StoreError> {
    conn.query_row(BAND_SQL, params![id, company, actor], |row| row.get(0))
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("taste rule {id}")))
}

const QUARANTINE_SQL: &str = "UPDATE inbox_taste_rules SET quarantined=1, quarantine_reason=?1, updated_at=?2 WHERE id=?3 AND company_id=?4 AND actor_id=?5";

const RESTORE_SQL: &str = "UPDATE inbox_taste_rules SET band='prompt', quarantined=0, quarantine_reason='', updated_at=?1 WHERE id=?2 AND company_id=?3 AND actor_id=?4";

impl StateraDb {
    /// Take a person's rule out of use. The stored band is left as it was.
    #[rustfmt::skip]
    pub fn di_quarantine_rule(&mut self, company_id: CompanyId, actor_id: u64, rule_id: i64, reason: &str) -> Result<Value, StoreError> {
        let actor = require_person(actor_id)?;
        let company = to_i64(company_id)?;
        let trimmed = reason.trim();
        let why = if trimmed.is_empty() { "Quarantined by owner" } else { trimmed };
        if why.chars().count() > 500 {
            return Err(StoreError::Conflict("quarantine reason exceeds 500 characters".to_owned()));
        }
        let band = rule_band(self.conn_ref(), company, actor, rule_id)?;
        let now = now_rfc();
        let n = self.conn_mut().execute(QUARANTINE_SQL, params![why, now, rule_id, company, actor])?;
        if n == 0 { return Err(StoreError::NotFound(format!("taste rule {rule_id}"))); }
        Ok(json!({ "id": rule_id, "quarantined": true, "band": band, "quarantine_reason": why }))
    }

    /// Put a rule back on prompt. Restore never returns a rule to auto.
    #[rustfmt::skip]
    pub fn di_restore_rule(&mut self, company_id: CompanyId, actor_id: u64, rule_id: i64) -> Result<Value, StoreError> {
        let actor = require_person(actor_id)?;
        let company = to_i64(company_id)?;
        let now = now_rfc();
        let n = self.conn_mut().execute(RESTORE_SQL, params![now, rule_id, company, actor])?;
        if n == 0 { return Err(StoreError::NotFound(format!("taste rule {rule_id}"))); }
        Ok(json!({ "id": rule_id, "quarantined": false, "band": "prompt", "quarantine_reason": "" }))
    }
}
