//! Human verdicts, batch approve, and agent await.

#![forbid(unsafe_code)]

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::decision_inbox::{
    DecisionItem, DecisionVerdict, SafetyFloor, batch_ok, closed_click_allowed, delegate_copy,
    floor_of, mint_auto,
};

use super::items::insert_item;
use super::rules::{bump_support, contradict_rules, learn_rule};
use super::{
    ItemRow, STALE_CARD, canonical_json, clamp_u8, is_terminal, load_by_dedupe, load_visible,
    now_rfc, rfc_plus_hours, to_core,
};
use crate::db::{StateraDb, StoreError, to_i64};

/// One human verdict. `verdict` and `payload_hash` are required.
#[derive(Debug)]
pub struct DecideInput<'a> {
    pub verdict: &'a str,
    pub payload_hash: &'a str,
    pub edited_json: &'a str,
    pub note: &'a str,
    pub dwell_ms: u64,
    pub defer_hours: i64,
    pub delegate_actor_id: Option<u64>,
}

impl<'a> DecideInput<'a> {
    #[rustfmt::skip]
    pub fn new(verdict: &'a str, payload_hash: &'a str) -> Self {
        Self {
            verdict, payload_hash, edited_json: "", note: "", dwell_ms: 0, defer_hours: 0,
            delegate_actor_id: None,
        }
    }
}

struct Applied {
    status: String,
    deferred_until: String,
    quiet_reason: String,
    copy_id: Option<i64>,
}

struct VerdictWrite<'a> {
    company: i64,
    item_id: i64,
    actor: i64,
    email: &'a str,
    verdict: &'a str,
    edited: &'a str,
    note: &'a str,
    payload_hash: &'a str,
    dwell_ms: i64,
    now: &'a str,
}

fn bounded<'a>(value: &'a str, max: usize, label: &str) -> Result<&'a str, StoreError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > max {
        return Err(StoreError::Conflict(format!(
            "{label} exceeds {max} characters"
        )));
    }
    Ok(trimmed)
}

const fn snooze_hours(raw: i64) -> i64 {
    let hours = if raw <= 0 { 4 } else { raw };
    if hours > 24 * 30 { 24 * 30 } else { hours }
}

const VERDICT_SQL: &str = "INSERT INTO inbox_verdicts (company_id, item_id, actor_id, actor_email, verdict, edited_json, note, payload_hash, dwell_ms, was_auto, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,0,?10)";

#[rustfmt::skip]
fn insert_verdict(conn: &Connection, write: &VerdictWrite<'_>) -> Result<(), StoreError> {
    conn.execute(VERDICT_SQL, params![
        write.company, write.item_id, write.actor, write.email, write.verdict, write.edited,
        write.note, write.payload_hash, write.dwell_ms, write.now,
    ])?;
    Ok(())
}

const UPDATE_DECISION_SQL: &str = "UPDATE inbox_items SET status=?1, deferred_until=?2, quiet_reason=?3, updated_at=?4 WHERE id=?5 AND company_id=?6 AND status IN ('open','deferred')";

#[rustfmt::skip]
fn update_decision(conn: &Connection, id: i64, company: i64, status: &str, deferred: &str, quiet: &str, now: &str) -> Result<(), StoreError> {
    let changed = conn.execute(UPDATE_DECISION_SQL, params![status, deferred, quiet, now, id, company])?;
    if changed == 0 { return Err(StoreError::Conflict(STALE_CARD.to_owned())); }
    Ok(())
}

#[rustfmt::skip]
fn kept(row: &ItemRow, status: &str, copy_id: Option<i64>) -> Applied {
    Applied { status: status.to_owned(), deferred_until: row.deferred_until.clone(), quiet_reason: row.quiet_reason.clone(), copy_id }
}

#[rustfmt::skip]
fn same_safety(left: &DecisionItem, right: &DecisionItem) -> bool {
    left.floor == right.floor && left.t1_marked == right.t1_marked && left.art9_marked == right.art9_marked
        && left.undo == right.undo && left.draft == right.draft
        && left.payload_hash == right.payload_hash && left.key_hash == right.key_hash
}

#[rustfmt::skip]
fn write_delegate(conn: &Connection, row: &ItemRow, recipient: u64, now: &str) -> Result<i64, StoreError> {
    if recipient == 0 {
        return Err(StoreError::Forbidden("Delegation needs a person".to_owned()));
    }
    let recipient_i = to_i64(recipient)?;
    if recipient_i == row.actor_id {
        return Err(StoreError::Conflict("Delegation stays with a different person".to_owned()));
    }
    let dedupe = format!("{}:delegate:{recipient}:{}", row.dedupe_key, row.id);
    if load_by_dedupe(conn, row.company_id, recipient_i, &dedupe)?.is_some() {
        return Err(StoreError::Conflict("already handed to this person".to_owned()));
    }
    let original = to_core(row);
    let copy = delegate_copy(&original, recipient);
    if !same_safety(&original, &copy) {
        return Err(StoreError::Integrity("delegate copy changed a safety field".to_owned()));
    }
    let mut next = row.clone();
    next.actor_id = recipient_i;
    next.dedupe_key = dedupe;
    "open".clone_into(&mut next.status);
    next.deferred_until.clear();
    next.quiet_reason.clear();
    now.clone_into(&mut next.created_at);
    now.clone_into(&mut next.updated_at);
    insert_item(conn, &next)
}

#[rustfmt::skip]
fn apply_defer(row: &ItemRow, hours: i64) -> Applied {
    let until = rfc_plus_hours(hours);
    let open = matches!(floor_of(&to_core(row)), SafetyFloor::Open);
    let (status, quiet) = if open {
        ("deferred", format!("Snoozed for {hours}h by user"))
    } else {
        ("open", format!("Reminder in {hours}h — this stays in view until you decide"))
    };
    Applied { status: status.to_owned(), deferred_until: until, quiet_reason: quiet, copy_id: None }
}

#[rustfmt::skip]
const fn needs_sentence(verdict: DecisionVerdict) -> bool {
    matches!(verdict, DecisionVerdict::Approve | DecisionVerdict::ApproveEdit | DecisionVerdict::LearnSimilar)
}

#[rustfmt::skip]
fn apply_learn(
    conn: &Connection, company: i64, actor: i64, row: &ItemRow, core: &DecisionItem, input: &DecideInput<'_>, now: &str,
) -> Result<Applied, StoreError> {
    if actor == 0 {
        return Err(StoreError::Forbidden("Taste rules belong to a person, not the shared inbox".to_owned()));
    }
    let spec = clamp_u8(row.specificity);
    if !mint_auto(core, DecisionVerdict::LearnSimilar, true, input.dwell_ms, spec) {
        return Err(StoreError::Forbidden("Safety floor or 1.5s review dwell blocks auto-rule minting".to_owned()));
    }
    learn_rule(conn, company, actor, row, floor_of(core).as_str(), now)?;
    Ok(kept(row, "approved", None))
}

#[rustfmt::skip]
fn apply_verdict(conn: &Connection, company: i64, actor: i64, row: &ItemRow, verdict: DecisionVerdict, input: &DecideInput<'_>, now: &str) -> Result<Applied, StoreError> {
    let core = to_core(row);
    let filled = !row.consequence.trim().is_empty();
    if needs_sentence(verdict) && !closed_click_allowed(&core, filled) {
        return Err(StoreError::Forbidden("A closed-floor card needs its consequence sentence before this action".to_owned()));
    }
    match verdict {
        DecisionVerdict::LearnSimilar => apply_learn(conn, company, actor, row, &core, input, now),
        DecisionVerdict::Approve => { bump_support(conn, company, actor, &row.key_hash, now)?; Ok(kept(row, "approved", None)) }
        DecisionVerdict::ApproveEdit => { contradict_rules(conn, company, actor, &row.key_hash, now)?; Ok(kept(row, "edited", None)) }
        DecisionVerdict::Defer => Ok(apply_defer(row, snooze_hours(input.defer_hours))),
        DecisionVerdict::Reject => Ok(kept(row, "rejected", None)),
        DecisionVerdict::Delegate => {
            let copy_id = write_delegate(conn, row, input.delegate_actor_id.unwrap_or(0), now)?;
            Ok(kept(row, "delegated", Some(copy_id)))
        }
    }
}

#[rustfmt::skip]
fn ensure_batch_shape(items: &[(i64, String)]) -> Result<(), StoreError> {
    if items.is_empty() || items.len() > 5 {
        return Err(StoreError::Forbidden("Batch approve accepts 1 to 5 cards".to_owned()));
    }
    for (idx, (id, _)) in items.iter().enumerate() {
        if items[..idx].iter().any(|(other, _)| other == id) {
            return Err(StoreError::Conflict(format!("decision {id} is listed twice")));
        }
    }
    Ok(())
}

struct VerdictHit {
    verdict: String,
    edited: String,
    note: String,
    was_auto: bool,
    created_at: String,
}

fn json_or_raw(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

const LATEST_SQL: &str = "SELECT verdict, edited_json, note, was_auto, created_at FROM inbox_verdicts WHERE company_id=?1 AND item_id=?2 ORDER BY id DESC LIMIT 1";

#[rustfmt::skip]
fn latest_verdict(conn: &Connection, company: i64, item_id: i64) -> Result<Option<VerdictHit>, StoreError> {
    conn.query_row(LATEST_SQL, params![company, item_id], |row| {
        Ok(VerdictHit {
            verdict: row.get(0)?, edited: row.get(1)?, note: row.get(2)?,
            was_auto: row.get::<_, i64>(3)? != 0, created_at: row.get(4)?,
        })
    }).optional().map_err(StoreError::from)
}

#[rustfmt::skip]
fn find_card(conn: &Connection, company: i64, actor: i64, item_id: Option<i64>, dedupe_key: Option<&str>) -> Result<ItemRow, StoreError> {
    if let Some(id) = item_id { return load_visible(conn, company, actor, id); }
    let key = dedupe_key.unwrap_or("").trim();
    if key.is_empty() {
        return Err(StoreError::Conflict("item id or dedupe key is required".to_owned()));
    }
    if let Some(row) = load_by_dedupe(conn, company, actor, key)? { return Ok(row); }
    if actor != 0 && let Some(row) = load_by_dedupe(conn, company, 0, key)? { return Ok(row); }
    Err(StoreError::NotFound(format!("decision {key}")))
}

impl StateraDb {
    /// Record one human verdict. The whole change commits or rolls back together.
    #[rustfmt::skip]
    pub fn di_decide(
        &mut self, company_id: CompanyId, actor_id: u64, actor_email: &str, item_id: i64,
        input: &DecideInput<'_>,
    ) -> Result<Value, StoreError> {
        let name = input.verdict.trim();
        let verdict = DecisionVerdict::parse_opt(name)
            .ok_or_else(|| StoreError::Forbidden(format!("unknown verdict {name}")))?;
        let email = bounded(actor_email, 320, "actor email")?;
        let note = bounded(input.note, 4_000, "note")?;
        let edited = canonical_json(input.edited_json)?;
        let company_i = to_i64(company_id)?;
        let actor_i = to_i64(actor_id)?;
        let dwell = i64::try_from(input.dwell_ms).unwrap_or(i64::MAX);
        let now = now_rfc();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = load_visible(&tx, company_i, actor_i, item_id)?;
        if row.payload_hash != input.payload_hash.trim() {
            return Err(StoreError::Conflict(STALE_CARD.to_owned()));
        }
        if is_terminal(&row.status) {
            let status = row.status.as_str();
            return Err(StoreError::Conflict(format!("decision {item_id} is already {status}")));
        }
        let applied = apply_verdict(&tx, company_i, actor_i, &row, verdict, input, &now)?;
        update_decision(
            &tx, row.id, company_i, &applied.status, &applied.deferred_until, &applied.quiet_reason, &now,
        )?;
        insert_verdict(&tx, &VerdictWrite {
            company: company_i, item_id: row.id, actor: actor_i, email, verdict: verdict.as_str(),
            edited: &edited, note, payload_hash: &row.payload_hash, dwell_ms: dwell, now: &now,
        })?;
        let fresh = load_visible(&tx, company_i, actor_i, item_id)?;
        let card = super::rules::card_value(&fresh, &now);
        tx.commit()?;
        Ok(json!({
            "verdict": verdict.as_str(), "status": fresh.status, "item_id": fresh.id,
            "copy_id": applied.copy_id, "item": card,
        }))
    }

    /// Approve every listed card, or none of them.
    #[rustfmt::skip]
    pub fn di_batch_approve(
        &mut self, company_id: CompanyId, actor_id: u64, actor_email: &str, items: &[(i64, String)],
    ) -> Result<Value, StoreError> {
        ensure_batch_shape(items)?;
        let email = bounded(actor_email, 320, "actor email")?;
        let company_i = to_i64(company_id)?;
        let actor_i = to_i64(actor_id)?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut cores = Vec::with_capacity(items.len());
        let mut rows = Vec::with_capacity(items.len());
        for (id, hash) in items {
            let row = load_visible(&tx, company_i, actor_i, *id)?;
            if row.payload_hash != hash.trim() {
                return Err(StoreError::Conflict(STALE_CARD.to_owned()));
            }
            if is_terminal(&row.status) {
                let status = row.status.as_str();
                return Err(StoreError::Conflict(format!("decision {id} is already {status}")));
            }
            cores.push(to_core(&row));
            rows.push(row);
        }
        if !batch_ok(&cores) {
            return Err(StoreError::Forbidden(
                "Batch approve refused: a card is closed-floor or not reversible".to_owned(),
            ));
        }
        let now = now_rfc();
        let mut approved = Vec::with_capacity(rows.len());
        for row in &rows {
            update_decision(&tx, row.id, company_i, "approved", &row.deferred_until, &row.quiet_reason, &now)?;
            bump_support(&tx, company_i, actor_i, &row.key_hash, &now)?;
            insert_verdict(&tx, &VerdictWrite {
                company: company_i, item_id: row.id, actor: actor_i, email, verdict: "approve",
                edited: "{}", note: "", payload_hash: &row.payload_hash, dwell_ms: 0, now: &now,
            })?;
            approved.push(row.id);
        }
        let count = approved.len();
        tx.commit()?;
        Ok(json!({ "approved": approved, "count": count }))
    }

    /// Latest human verdict for one card. Pending stays true while the card is open or snoozed.
    #[rustfmt::skip]
    pub fn di_await_decision(
        &self, company_id: CompanyId, actor_id: u64, item_id: Option<i64>, dedupe_key: Option<&str>,
    ) -> Result<Value, StoreError> {
        let company_i = to_i64(company_id)?;
        let actor_i = to_i64(actor_id)?;
        let conn = self.conn_ref();
        let row = find_card(conn, company_i, actor_i, item_id, dedupe_key)?;
        let hit = latest_verdict(conn, company_i, row.id)?;
        let pending = matches!(row.status.as_str(), "open" | "deferred");
        let floor = floor_of(&to_core(&row)).as_str();
        let verdict = hit.as_ref().map(|item| item.verdict.clone());
        let edited = hit.as_ref().map_or_else(|| json!({}), |item| json_or_raw(&item.edited));
        let note = hit.as_ref().map(|item| item.note.clone()).unwrap_or_default();
        let was_auto = hit.as_ref().is_some_and(|item| item.was_auto);
        let decided_at = hit.as_ref().map(|item| item.created_at.clone());
        Ok(json!({
            "pending": pending, "item_id": row.id, "dedupe_key": row.dedupe_key, "status": row.status,
            "payload_hash": row.payload_hash, "title": row.title, "floor_of": floor,
            "verdict": verdict, "edited_json": edited, "note": note, "was_auto": was_auto,
            "decided_at": decided_at,
        }))
    }
}
