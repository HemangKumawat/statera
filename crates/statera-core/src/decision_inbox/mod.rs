//! Pure `#![forbid(unsafe_code)]` safety & attention-filter kernel for Statera's
//! Universal Decision Inbox (`decision-inbox` Ring-1 module).
//!
//! Mirrors `proof/DecisionInboxSafety.lean` (44 kernel-checked theorems, 0 `sorryAx`) 1-to-1.
//! Works identically across every vertical (`community-chapter-de`, `hospitality-de`,
//! `university-lab-de`, `community-custom` / solo builders) while keeping safety floors
//! strictly invariant across packs and isolating taste rules per `(company_id, actor_id)`.


mod types;
pub use types::*;

pub const CONFIDENCE_MIN: u16 = 7_000;
pub const SPEC_MIN: u8 = 2;
pub const EXTERNAL_SPEC_MIN: u8 = 3;
pub const REJECT_SUPPORT_MIN: u32 = 3;
pub const DWELL_MIN_MS: u64 = 1_500;
pub const BATCH_MAX: usize = 5;
pub const URGENT_BP: u16 = 8_000;
pub const SURPRISE_MAX_BP: u16 = 500;
/// Pack-invariant floor admission (`DecisionInboxSafety.admitFloor`).
pub const fn admit_floor(_pack: InboxPack, src: DecisionSource, marks: SafetyMarks) -> SafetyFloor {
    if marks.t1 {
        SafetyFloor::Tier1Strict
    } else if marks.art9 {
        SafetyFloor::Art9
    } else if matches!(src, DecisionSource::Sepa) {
        SafetyFloor::Financial
    } else if marks.destructive {
        SafetyFloor::Destructive
    } else if marks.privilege || matches!(src, DecisionSource::StewardEnroll) {
        SafetyFloor::Privilege
    } else if matches!(src, DecisionSource::MessageDraft) {
        SafetyFloor::ExternalSend
    } else if matches!(src, DecisionSource::UnknownSource) {
        SafetyFloor::Unknown
    } else {
        SafetyFloor::Open
    }
}

/// Effective floor (`DecisionInboxSafety.floorOf`): marks override stored labels.
pub const fn floor_of(item: &DecisionItem) -> SafetyFloor {
    if item.t1_marked {
        SafetyFloor::Tier1Strict
    } else if item.art9_marked {
        SafetyFloor::Art9
    } else {
        item.floor
    }
}

pub const fn delegable(item: &DecisionItem) -> bool {
    matches!((floor_of(item), item.undo), (SafetyFloor::Open, UndoClass::Local))
        && item.confidence_bp >= CONFIDENCE_MIN
        && item.has_inverse
}

pub const fn is_stale(rule: &TasteRule, now: u64) -> bool {
    now > rule.expires_at || rule.applies >= rule.max_applies || rule.contradict >= 1
}

const fn rule_gates(rule: &TasteRule, now: u64) -> bool {
    rule.specificity >= SPEC_MIN && !rule.born_from_auto && !rule.quarantined && !is_stale(rule, now)
}

pub const fn rule_may_auto(rule: &TasteRule, now: u64) -> bool {
    match (rule.band, rule.floor_at_learn, rule.action) {
        (RuleBand::Auto, SafetyFloor::Open, DecisionVerdict::Approve) => rule_gates(rule, now),
        (RuleBand::Auto, SafetyFloor::Open, DecisionVerdict::Reject) => {
            rule.support >= REJECT_SUPPORT_MIN && rule_gates(rule, now)
        }
        _ => false,
    }
}

pub const fn auto_verb_ok(v: DraftVerb) -> bool {
    matches!(v, DraftVerb::ApplyLocal | DraftVerb::KeepLocal | DraftVerb::Snooze)
}

pub const fn may_auto_apply(item: &DecisionItem, rule: &TasteRule, now: u64, presented_hash: u64) -> bool {
    delegable(item)
        && rule_may_auto(rule, now)
        && auto_verb_ok(item.draft)
        && rule.match_hash == item.key_hash
        && item.key_hash != 0
        && presented_hash == item.payload_hash
        && rule.actor_id == item.actor_id
        && rule.company_id == item.company_id
}

pub const fn switch_live(sw: OwnerSwitch, now: u64) -> bool {
    now < sw.external_send_until
}

pub const fn may_auto_external(
    item: &DecisionItem,
    rule: &TasteRule,
    sw: OwnerSwitch,
    now: u64,
    presented_hash: u64,
) -> bool {
    matches!(floor_of(item), SafetyFloor::ExternalSend)
        && !item.t1_marked
        && !item.art9_marked
        && switch_live(sw, now)
        && matches!(rule.band, RuleBand::Auto)
        && matches!(rule.floor_at_learn, SafetyFloor::ExternalSend)
        && matches!(rule.action, DecisionVerdict::Approve)
        && rule.specificity >= EXTERNAL_SPEC_MIN
        && !rule.born_from_auto
        && !rule.quarantined
        && !is_stale(rule, now)
        && rule.match_hash == item.key_hash
        && item.key_hash != 0
        && presented_hash == item.payload_hash
        && rule.actor_id == item.actor_id
        && rule.company_id == item.company_id
        && matches!(item.draft, DraftVerb::Send)
}

pub const fn mint_auto(item: &DecisionItem, verdict: DecisionVerdict, human: bool, dwell_ms: u64, spec: u8) -> bool {
    human
        && matches!(verdict, DecisionVerdict::LearnSimilar)
        && delegable(item)
        && dwell_ms >= DWELL_MIN_MS
        && spec >= SPEC_MIN
}

pub fn batch_ok(items: &[DecisionItem]) -> bool {
    !items.is_empty() && items.len() <= BATCH_MAX && items.iter().all(delegable)
}

pub fn delegate_copy(item: &DecisionItem, new_actor_id: u64) -> DecisionItem {
    let mut copy = item.clone();
    copy.actor_id = new_actor_id;
    copy
}

pub const fn lane(item: &DecisionItem, overdue: bool) -> u8 {
    if matches!(floor_of(item), SafetyFloor::Open) {
        if overdue || item.urgency_bp >= URGENT_BP { 1 } else { 2 }
    } else {
        0
    }
}

pub const fn score(base: u32, delta_up: u32, delta_down: u32, open_floor: bool) -> u32 {
    if open_floor {
        let cap = base / 5;
        let up = if delta_up < cap { delta_up } else { cap };
        let down = if delta_down < cap { delta_down } else { cap };
        base.saturating_add(up).saturating_sub(down)
    } else {
        base
    }
}

pub const fn draft_allowed(item: &DecisionItem, verb: DraftVerb) -> bool {
    match floor_of(item) {
        SafetyFloor::Tier1Strict => matches!(verb, DraftVerb::KeepLocal | DraftVerb::Snooze),
        SafetyFloor::Art9 => !matches!(
            verb,
            DraftVerb::CloudComplete | DraftVerb::Send | DraftVerb::Pay | DraftVerb::SetRole | DraftVerb::Delete
        ),
        _ => true,
    }
}

pub const fn closed_click_allowed(item: &DecisionItem, consequence_non_empty: bool) -> bool {
    matches!(floor_of(item), SafetyFloor::Open) || consequence_non_empty
}

pub const fn autos_armed(surprise_bp: u16) -> bool {
    surprise_bp <= SURPRISE_MAX_BP
}

/// Deterministic FNV-1a 64-bit hash (nonzero) for payload or canonical shape keys.
pub fn fnv1a_nonzero(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for b in part.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h ^= 0x1f;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

/// Compute shape hash + specificity from concrete non-empty whitelisted fields.
/// Returns `(0, 0)` if fewer than 2 fields are bound (wildcard, never auto-fires).
pub fn shape_key(source: DecisionSource, verb: DraftVerb, requester: &str, topic: &str) -> (u64, u8) {
    let req = requester.trim().to_ascii_lowercase();
    let top = topic.trim().to_ascii_lowercase();
    let mut spec: u8 = 2; // source + verb
    if !req.is_empty() {
        spec = spec.saturating_add(1);
    }
    if !top.is_empty() {
        spec = spec.saturating_add(1);
    }
    if req.is_empty() && top.is_empty() {
        return (0, 0);
    }
    (fnv1a_nonzero(&[source.as_str(), verb.as_str(), &req, &top]), spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_item() -> DecisionItem {
        DecisionItem {
            company_id: 1,
            actor_id: 7,
            floor: SafetyFloor::Open,
            undo: UndoClass::Local,
            confidence_bp: 8_500,
            urgency_bp: 5_000,
            payload_hash: 42,
            key_hash: 99,
            t1_marked: false,
            art9_marked: false,
            has_inverse: true,
            draft: DraftVerb::ApplyLocal,
        }
    }

    fn good_rule() -> TasteRule {
        TasteRule {
            company_id: 1,
            actor_id: 7,
            floor_at_learn: SafetyFloor::Open,
            band: RuleBand::Auto,
            action: DecisionVerdict::Approve,
            specificity: 3,
            support: 4,
            contradict: 0,
            applies: 1,
            max_applies: 20,
            born_from_auto: false,
            quarantined: false,
            match_hash: 99,
            expires_at: 10_000,
        }
    }

    #[test]
    fn sepa_never_auto_across_all_packs() {
        for pack in [InboxPack::Personal, InboxPack::Community, InboxPack::Hospitality, InboxPack::Lab] {
            let fl = admit_floor(pack, DecisionSource::Sepa, SafetyMarks::default());
            assert_eq!(fl, SafetyFloor::Financial);
            let mut item = open_item();
            item.floor = fl;
            assert!(!may_auto_apply(&item, &good_rule(), 100, 42));
            assert!(!may_auto_external(&item, &good_rule(), OwnerSwitch { external_send_until: 9_999 }, 100, 42));
        }
    }

    #[test]
    fn t1_and_art9_override_stored_open_and_block_cloud() {
        let mut t1 = open_item();
        t1.t1_marked = true;
        assert!(!may_auto_apply(&t1, &good_rule(), 100, 42));
        assert!(!draft_allowed(&t1, DraftVerb::CloudComplete));
        assert!(draft_allowed(&t1, DraftVerb::KeepLocal));

        let mut a9 = open_item();
        a9.art9_marked = true;
        assert!(!may_auto_apply(&a9, &good_rule(), 100, 42));
        assert!(!draft_allowed(&a9, DraftVerb::Send));
    }

    #[test]
    fn anti_rubber_stamp_batch_and_delegation() {
        let ok = open_item();
        let mut closed = open_item();
        closed.floor = SafetyFloor::Privilege;
        assert!(mint_auto(&ok, DecisionVerdict::LearnSimilar, true, 1_500, 2));
        assert!(!mint_auto(&ok, DecisionVerdict::LearnSimilar, true, 1_499, 2));
        assert!(!mint_auto(&ok, DecisionVerdict::Approve, true, 5_000, 3));
        assert!(!batch_ok(&[ok, closed.clone()]));
        assert_eq!(floor_of(&delegate_copy(&closed, 99)), SafetyFloor::Privilege);
        assert!(!closed_click_allowed(&closed, false));
        assert!(closed_click_allowed(&closed, true));
    }

    #[test]
    fn ranking_bounds_and_isolation() {
        assert_eq!(score(10_000, 9_999, 0, false), 10_000);
        assert_eq!(score(10_000, 9_999, 0, true), 12_000);
        assert_eq!(score(10_000, 0, 9_999, true), 8_000);
        let mut r = good_rule();
        r.actor_id = 8;
        assert!(!may_auto_apply(&open_item(), &r, 100, 42));
        assert!(!autos_armed(501));
        assert!(autos_armed(500));
    }
}
