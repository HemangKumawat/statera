//! Propose, idempotent upsert, and pack-tuned starter cards.

#![forbid(unsafe_code)]

use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::decision_inbox::{
    DecisionItem, DecisionSource, DraftVerb, InboxPack, SafetyFloor, SafetyMarks, UndoClass,
    admit_floor, draft_allowed, floor_of, shape_key,
};

use super::{
    DEFAULT_ROLLBACK, HashParts, ItemRow, STALE_CARD, active_pack, canonical_json, clamp_u16,
    is_terminal, load_by_dedupe, now_rfc, payload_hash, require_text,
};
use crate::db::{StateraDb, StoreError, to_i64};

/// Independent safety marks. A later propose never clears one that was set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent safety marks from the decision kernel, not one mode"
)]
pub struct ProposeMarks {
    pub t1: bool,
    pub art9: bool,
    pub destructive: bool,
    pub privilege: bool,
}

/// One proposal. Only the five sentences are required; everything else has a safe default.
#[derive(Debug)]
pub struct ProposeDecisionInput<'a> {
    pub source_kind: &'a str,
    pub dedupe_key: &'a str,
    pub title: &'a str,
    pub why: &'a str,
    pub consequence: &'a str,
    pub floor: &'a str,
    pub undo_class: &'a str,
    pub draft_verb: &'a str,
    pub requester_key: &'a str,
    pub topic_key: &'a str,
    pub draft_json: &'a str,
    pub rollback_text: &'a str,
    pub due_at: &'a str,
    pub expires_at: &'a str,
    pub urgency_bp: Option<u16>,
    pub impact_bp: Option<u16>,
    pub confidence_bp: Option<u16>,
    pub requester_rank: Option<i64>,
    pub topic_rank: Option<i64>,
    pub marks: ProposeMarks,
    pub has_inverse: bool,
    pub org_shared: bool,
}

impl<'a> ProposeDecisionInput<'a> {
    #[rustfmt::skip]
    pub fn new(source_kind: &'a str, dedupe_key: &'a str, title: &'a str, why: &'a str, consequence: &'a str) -> Self {
        Self {
            source_kind, dedupe_key, title, why, consequence,
            floor: "", undo_class: "", draft_verb: "", requester_key: "", topic_key: "",
            draft_json: "", rollback_text: "", due_at: "", expires_at: "",
            urgency_bp: None, impact_bp: None, confidence_bp: None,
            requester_rank: None, topic_rank: None, marks: ProposeMarks::default(),
            has_inverse: false, org_shared: false,
        }
    }
}

#[rustfmt::skip]
fn blank(now: &str) -> ItemRow {
    ItemRow {
        urgency_bp: 5_000, impact_bp: 5_000, confidence_bp: 7_500,
        requester_rank: 50, topic_rank: 50, key_hash: "0".to_owned(),
        draft_json: "{}".to_owned(), rollback_text: DEFAULT_ROLLBACK.to_owned(),
        status: "open".to_owned(), created_at: now.to_owned(), updated_at: now.to_owned(),
        ..ItemRow::default()
    }
}

const fn stricter(left: SafetyFloor, right: SafetyFloor) -> SafetyFloor {
    if left.severity_rank() >= right.severity_rank() {
        left
    } else {
        right
    }
}

fn put(dst: &mut String, src: &str) {
    let trimmed = src.trim();
    if !trimmed.is_empty() {
        trimmed.clone_into(dst);
    }
}

fn apply_text(row: &mut ItemRow, input: &ProposeDecisionInput<'_>) -> Result<(), StoreError> {
    put(&mut row.title, input.title);
    put(&mut row.why, input.why);
    put(&mut row.consequence, input.consequence);
    put(&mut row.requester_key, input.requester_key);
    put(&mut row.topic_key, input.topic_key);
    put(&mut row.due_at, input.due_at);
    put(&mut row.expires_at, input.expires_at);
    put(&mut row.rollback_text, input.rollback_text);
    put(&mut row.source_kind, input.source_kind);
    put(&mut row.draft_verb, input.draft_verb);
    put(&mut row.undo_class, input.undo_class);
    let draft = input.draft_json.trim();
    if !draft.is_empty() && draft != "{}" {
        row.draft_json = canonical_json(draft)?;
    }
    Ok(())
}

#[rustfmt::skip]
fn seal(row: &mut ItemRow, pack: InboxPack, marks: ProposeMarks) -> Result<(), StoreError> {
    let source = DecisionSource::parse_strict(&row.source_kind);
    let verb = if row.draft_verb.trim().is_empty() { DraftVerb::KeepLocal } else { DraftVerb::parse_strict(&row.draft_verb) };
    let marks = SafetyMarks {
        t1: row.t1_marked || marks.t1, art9: row.art9_marked || marks.art9,
        destructive: marks.destructive, privilege: marks.privilege,
    };
    row.t1_marked = marks.t1;
    row.art9_marked = marks.art9;
    let admitted = admit_floor(pack, source, marks);
    let mut floor = if row.floor.trim().is_empty() { admitted } else { stricter(admitted, SafetyFloor::parse_strict(&row.floor)) };
    if marks.t1 { floor = SafetyFloor::Tier1Strict; } else if marks.art9 { floor = SafetyFloor::Art9; }
    let undo = if row.undo_class.trim().is_empty() {
        if matches!(floor, SafetyFloor::Open) { UndoClass::Local } else { UndoClass::Irreversible }
    } else { UndoClass::parse_strict(&row.undo_class) };
    source.as_str().clone_into(&mut row.source_kind);
    verb.as_str().clone_into(&mut row.draft_verb);
    floor.as_str().clone_into(&mut row.floor);
    undo.as_str().clone_into(&mut row.undo_class);
    let (key, spec) = shape_key(source, verb, &row.requester_key, &row.topic_key);
    let probe = DecisionItem {
        company_id: 0, actor_id: 0, floor, undo, draft: verb, key_hash: key, payload_hash: 0,
        confidence_bp: clamp_u16(row.confidence_bp), urgency_bp: clamp_u16(row.urgency_bp),
        t1_marked: marks.t1, art9_marked: marks.art9, has_inverse: row.has_inverse,
    };
    if !draft_allowed(&probe, verb) {
        return Err(StoreError::Forbidden(format!("draft verb {} is not allowed on the {} floor", verb.as_str(), floor_of(&probe).as_str())));
    }
    row.key_hash = key.to_string();
    row.specificity = i64::from(spec);
    row.payload_hash = payload_hash(&HashParts {
        source: &row.source_kind, verb: &row.draft_verb, floor: &row.floor, undo: &row.undo_class,
        title: &row.title, why: &row.why, consequence: &row.consequence, draft_json: &row.draft_json,
        t1: row.t1_marked, art9: row.art9_marked, has_inverse: row.has_inverse,
        requester: &row.requester_key, topic: &row.topic_key,
    });
    Ok(())
}

#[rustfmt::skip]
fn build_proposal(company: i64, actor: i64, pack: InboxPack, input: &ProposeDecisionInput<'_>, now: &str) -> Result<ItemRow, StoreError> {
    require_text(input.source_kind, "source_kind")?;
    require_text(input.dedupe_key, "dedupe_key")?;
    require_text(input.title, "title")?;
    require_text(input.why, "why")?;
    require_text(input.consequence, "consequence")?;
    let mut row = blank(now);
    row.company_id = company;
    row.actor_id = actor;
    input.dedupe_key.trim().clone_into(&mut row.dedupe_key);
    pack.as_str().clone_into(&mut row.pack);
    row.urgency_bp = i64::from(input.urgency_bp.unwrap_or(5_000));
    let impact = input.impact_bp.unwrap_or_else(|| DecisionSource::parse_strict(input.source_kind).default_impact_bp());
    row.impact_bp = i64::from(impact);
    row.confidence_bp = i64::from(input.confidence_bp.unwrap_or(7_500));
    row.requester_rank = input.requester_rank.unwrap_or(50);
    row.topic_rank = input.topic_rank.unwrap_or(50);
    row.has_inverse = input.has_inverse;
    apply_text(&mut row, input)?;
    input.floor.trim().clone_into(&mut row.floor);
    seal(&mut row, pack, input.marks)?;
    Ok(row)
}

#[rustfmt::skip]
fn merge_open(existing: &ItemRow, pack: InboxPack, input: &ProposeDecisionInput<'_>, now: &str) -> Result<ItemRow, StoreError> {
    let prior = SafetyFloor::parse_strict(&existing.floor);
    let explicit = if input.floor.trim().is_empty() { prior } else { stricter(prior, SafetyFloor::parse_strict(input.floor)) };
    let mut row = existing.clone();
    now.clone_into(&mut row.updated_at);
    pack.as_str().clone_into(&mut row.pack);
    row.has_inverse |= input.has_inverse;
    if let Some(v) = input.urgency_bp { row.urgency_bp = i64::from(v); }
    if let Some(v) = input.impact_bp { row.impact_bp = i64::from(v); }
    if let Some(v) = input.confidence_bp { row.confidence_bp = i64::from(v); }
    if let Some(v) = input.requester_rank { row.requester_rank = v; }
    if let Some(v) = input.topic_rank { row.topic_rank = v; }
    apply_text(&mut row, input)?;
    explicit.as_str().clone_into(&mut row.floor);
    seal(&mut row, pack, input.marks)?;
    Ok(row)
}

const INSERT_SQL: &str = "INSERT INTO inbox_items (company_id, actor_id, source_kind, dedupe_key, floor, undo_class, draft_verb, urgency_bp, impact_bp, confidence_bp, requester_key, requester_rank, topic_key, topic_rank, payload_hash, key_hash, specificity, has_inverse, t1_marked, art9_marked, title, why, consequence, draft_json, rollback_text, pack, status, due_at, deferred_until, expires_at, quiet_reason, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33)";

#[rustfmt::skip]
pub(super) fn insert_item(conn: &Connection, row: &ItemRow) -> Result<i64, StoreError> {
    conn.execute(INSERT_SQL, params![
        row.company_id, row.actor_id, row.source_kind, row.dedupe_key, row.floor, row.undo_class,
        row.draft_verb, row.urgency_bp, row.impact_bp, row.confidence_bp, row.requester_key,
        row.requester_rank, row.topic_key, row.topic_rank, row.payload_hash, row.key_hash,
        row.specificity, i64::from(row.has_inverse), i64::from(row.t1_marked), i64::from(row.art9_marked),
        row.title, row.why, row.consequence, row.draft_json, row.rollback_text, row.pack, row.status,
        row.due_at, row.deferred_until, row.expires_at, row.quiet_reason, row.created_at, row.updated_at,
    ])?;
    Ok(conn.last_insert_rowid())
}

const UPDATE_OPEN_SQL: &str = "UPDATE inbox_items SET source_kind=?1, floor=?2, undo_class=?3, draft_verb=?4, urgency_bp=?5, impact_bp=?6, confidence_bp=?7, requester_key=?8, requester_rank=?9, topic_key=?10, topic_rank=?11, payload_hash=?12, key_hash=?13, specificity=?14, has_inverse=?15, t1_marked=?16, art9_marked=?17, title=?18, why=?19, consequence=?20, draft_json=?21, rollback_text=?22, pack=?23, due_at=?24, expires_at=?25, updated_at=?26 WHERE id=?27 AND company_id=?28 AND status IN ('open','deferred')";

#[rustfmt::skip]
fn update_open(conn: &Connection, row: &ItemRow) -> Result<(), StoreError> {
    let changed = conn.execute(UPDATE_OPEN_SQL, params![
        row.source_kind, row.floor, row.undo_class, row.draft_verb, row.urgency_bp, row.impact_bp,
        row.confidence_bp, row.requester_key, row.requester_rank, row.topic_key, row.topic_rank,
        row.payload_hash, row.key_hash, row.specificity, i64::from(row.has_inverse),
        i64::from(row.t1_marked), i64::from(row.art9_marked), row.title, row.why, row.consequence,
        row.draft_json, row.rollback_text, row.pack, row.due_at, row.expires_at, row.updated_at,
        row.id, row.company_id,
    ])?;
    if changed == 0 { return Err(StoreError::Conflict(STALE_CARD.to_owned())); }
    Ok(())
}

#[rustfmt::skip]
fn upsert(tx: &Connection, company: i64, actor: i64, pack: InboxPack, input: &ProposeDecisionInput<'_>, now: &str) -> Result<(&'static str, ItemRow), StoreError> {
    let dedupe = require_text(input.dedupe_key, "dedupe_key")?;
    if let Some(found) = load_by_dedupe(tx, company, actor, dedupe)? {
        if is_terminal(&found.status) { return Ok(("unchanged", found)); }
        let merged = merge_open(&found, pack, input, now)?;
        update_open(tx, &merged)?;
        return Ok(("refreshed", merged));
    }
    let mut created = build_proposal(company, actor, pack, input, now)?;
    created.id = insert_item(tx, &created)?;
    Ok(("created", created))
}

impl StateraDb {
    /// Insert or refresh one card. The same open dedupe key updates in place.
    #[rustfmt::skip]
    pub fn di_propose(&mut self, company_id: CompanyId, actor_id: u64, input: &ProposeDecisionInput<'_>) -> Result<Value, StoreError> {
        let company_i = to_i64(company_id)?;
        let person_i = to_i64(actor_id)?;
        let row_actor = if input.org_shared || actor_id == 0 { 0 } else { person_i };
        let pack = active_pack(self, company_id)?;
        let now = now_rfc();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (label, row) = upsert(&tx, company_i, row_actor, pack, input, &now)?;
        let card = super::rules::card_value(&row, &now);
        tx.commit()?;
        Ok(json!({ "upsert": label, "item": card }))
    }

    /// Insert the four starter cards for the active pack. Existing keys are left alone.
    #[rustfmt::skip]
    pub fn di_seed_starter(&mut self, company_id: CompanyId, actor_id: u64) -> Result<Value, StoreError> {
        let company_i = to_i64(company_id)?;
        let actor_i = to_i64(actor_id)?;
        let pack = active_pack(self, company_id)?;
        let now = now_rfc();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut created = Vec::new();
        for line in SEED_TABLE.lines() {
            let line = line.trim();
            if line.is_empty() { continue; }
            if let Some(key) = seed_one(&tx, company_i, actor_i, pack, line, &now)? { created.push(key); }
        }
        let count = created.len();
        tx.commit()?;
        Ok(json!({ "pack": pack.as_str(), "created": created, "count": count }))
    }
}

/// kind|source|verb|undo|urgency|confidence|inverse|privilege|requester|topic|draft|rollback|consequence
const SEED_TABLE: &str = r#"
release-v2.0-rc1|release_candidate|apply_local|local|6000|8000|1|0|release|v2.0-rc1|{"channel":"rc"}|Revert the local apply of this release candidate.|Shipping the candidate changes what people run next.
steward-enroll|steward_enroll|set_role|irreversible|7000|8000|0|1|steward|role|{}|This enrollment cannot be undone from here.|The named person gains a steward role and tool access.
baseline-refine|baseline_refine|apply_local|local|4000|8000|1|0|baseline|practice|{"pillar":"baseline"}|Restore the previous baseline text.|Refining the baseline changes the practice everyone follows.
calendar-conflict|calendar_conflict|move_event|local|8500|8000|1|0|calendar|conflict|{"shift":"later"}|Move the event back to its original time.|Moving the event changes who shows up when.
"#;

const COPY: &str = r"
community|release-v2.0-rc1|Omarchy release candidate v2.0-rc1|Review the Omarchy-style release candidate v2.0-rc1 before it ships.
hospitality|release-v2.0-rc1|House release candidate v2.0-rc1|Review the house service release candidate v2.0-rc1 before guests see it.
lab|release-v2.0-rc1|Lab release candidate v2.0-rc1|Review the lab workflow release candidate v2.0-rc1 before instruments change.
personal|release-v2.0-rc1|Personal release candidate v2.0-rc1|Review your own release candidate v2.0-rc1 before the toolbox changes.
community|steward-enroll|Canva/Claude steward enrollment|Grant Canva and Claude steward access. This is a privilege change.
hospitality|steward-enroll|Front-desk steward enrollment|Grant front-desk steward access. This is a privilege change.
lab|steward-enroll|Instrument steward enrollment|Grant instrument steward access. This is a privilege change.
personal|steward-enroll|Toolbox steward enrollment|Grant toolbox steward access. This is a privilege change.
community|baseline-refine|Best-practice baseline refinement|Refine the best-practice baseline the community team follows.
hospitality|baseline-refine|Service baseline refinement|Refine the service baseline the house follows.
lab|baseline-refine|Lab baseline refinement|Refine the lab baseline the bench follows.
personal|baseline-refine|Personal baseline refinement|Refine the baseline you follow on your own work.
community|calendar-conflict|Community calendar conflict|Two community events overlap. Move one. This card has an inverse.
hospitality|calendar-conflict|House calendar conflict|Two house events overlap. Move one. This card has an inverse.
lab|calendar-conflict|Lab calendar conflict|Two lab bookings overlap. Move one. This card has an inverse.
personal|calendar-conflict|Personal calendar conflict|Two personal events overlap. Move one. This card has an inverse.
";

fn col<'a>(cols: &'a [&str], index: usize) -> &'a str {
    cols.get(index).copied().unwrap_or("")
}

fn copy_for(pack: &str, kind: &str) -> Result<(&'static str, &'static str), StoreError> {
    for line in COPY.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(4, '|');
        let Some(pack_id) = parts.next() else {
            continue;
        };
        let Some(kind_id) = parts.next() else {
            continue;
        };
        if pack_id == pack && kind_id == kind {
            let title = parts.next().unwrap_or("Starter decision");
            let why = parts.next().unwrap_or("Review this starter.");
            return Ok((title, why));
        }
    }
    Err(StoreError::Integrity(format!(
        "missing starter copy for {pack}/{kind}"
    )))
}

const fn steward_bits(pack: InboxPack) -> (&'static str, &'static str) {
    match pack {
        InboxPack::Community => (
            "canva-claude",
            r#"{"tools":["canva","claude"],"role":"steward"}"#,
        ),
        InboxPack::Hospitality => (
            "guest-messages",
            r#"{"tools":["guest-desk"],"role":"steward"}"#,
        ),
        InboxPack::Lab => (
            "instrument",
            r#"{"tools":["instrument-log"],"role":"steward"}"#,
        ),
        InboxPack::Personal => ("toolbox", r#"{"tools":["toolbox"],"role":"steward"}"#),
    }
}

#[rustfmt::skip]
fn seed_one(tx: &Connection, company: i64, actor: i64, pack: InboxPack, line: &str, now: &str) -> Result<Option<String>, StoreError> {
    let cols: Vec<&str> = line.split('|').collect();
    let kind = col(&cols, 0);
    if kind.is_empty() { return Ok(None); }
    let pack_id = pack.as_str();
    let dedupe = format!("starter:{pack_id}:{kind}");
    if load_by_dedupe(tx, company, actor, &dedupe)?.is_some() { return Ok(None); }
    let (title, why) = copy_for(pack_id, kind)?;
    let (topic, draft) = if kind == "steward-enroll" { steward_bits(pack) } else { (col(&cols, 9), col(&cols, 10)) };
    let mut input = ProposeDecisionInput::new(col(&cols, 1), &dedupe, title, why, col(&cols, 12));
    input.draft_verb = col(&cols, 2);
    input.undo_class = col(&cols, 3);
    input.urgency_bp = col(&cols, 4).parse().ok();
    input.confidence_bp = col(&cols, 5).parse().ok();
    input.has_inverse = col(&cols, 6) == "1";
    input.marks.privilege = col(&cols, 7) == "1";
    input.requester_key = col(&cols, 8);
    input.topic_key = topic;
    input.draft_json = draft;
    input.rollback_text = col(&cols, 11);
    let row = build_proposal(company, actor, pack, &input, now)?;
    insert_item(tx, &row)?;
    Ok(Some(dedupe))
}
