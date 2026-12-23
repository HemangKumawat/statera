//! Slice S6 CRM, Consent/DND, Deterministic Workflows & Portable Snapshots
//! mirroring `proof/GrowthAndWorkflows.lean` 1-to-1.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Sms,
    Email,
    Whatsapp,
    Call,
    Webchat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DndStatus {
    Inactive,
    Active,
    Permanent,
}

impl DndStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Permanent => "permanent",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "permanent" => Self::Permanent,
            "active" => Self::Active,
            _ => Self::Inactive,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentBasis {
    Consent,
    Contract,
    LegitimateInterest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendPurpose {
    Promo,
    Transactional,
    Review,
    MissedCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendDecision {
    AllowSend,
    DeferQuietWindow,
    HoldNeedsCarrierPrice,
    DenyBlockedDndOrConsent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrollStepOutcome {
    Fired,
    StoppedBudget,
    DuplicateNoop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OppStatus {
    Open,
    Won,
    Lost,
    Abandoned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotOutcome {
    Applied,
    RejectedStaleVersion,
}

/// Mirrors `Statera.Growth.admitWorkflowEdge`.
pub fn admit_workflow_edge(is_goto: bool, max_visits: u64) -> bool {
    if is_goto { max_visits > 0 } else { true }
}

/// Mirrors `Statera.Growth.evalGotoStep`.
pub fn eval_goto_step(visits: u64, max_visits: u64) -> (u64, EnrollStepOutcome) {
    if visits >= max_visits {
        (visits, EnrollStepOutcome::StoppedBudget)
    } else {
        (visits.saturating_add(1), EnrollStepOutcome::Fired)
    }
}

/// Mirrors `Statera.Growth.enrollContact`.
pub fn enroll_contact(allow_reentry: bool, already_enrolled: bool) -> bool {
    !already_enrolled || allow_reentry
}

/// Mirrors `Statera.Growth.isBlockedByDndOrConsent`.
pub fn is_blocked_by_dnd_or_consent(
    global_dnd: bool,
    channel_dnd: DndStatus,
    purpose: SendPurpose,
    has_explicit_consent: bool,
) -> bool {
    global_dnd
        || channel_dnd == DndStatus::Active
        || channel_dnd == DndStatus::Permanent
        || (matches!(purpose, SendPurpose::Promo | SendPurpose::Review) && !has_explicit_consent)
}

/// Parameters for evaluating an outbound CRM/workflow send against `GrowthAndWorkflows.lean`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "1-to-1 mirror of Statera.Growth.evaluateSendIntent parameters in proof/GrowthAndWorkflows.lean"
)]
pub struct SendPolicyInput {
    pub global_dnd: bool,
    pub channel_dnd: DndStatus,
    pub purpose: SendPurpose,
    pub has_explicit_consent: bool,
    pub in_quiet_window: bool,
    pub has_known_carrier_price: bool,
}

/// Mirrors `Statera.Growth.evaluateSendIntent`.
pub fn evaluate_send_intent(inp: SendPolicyInput) -> SendDecision {
    if is_blocked_by_dnd_or_consent(
        inp.global_dnd,
        inp.channel_dnd,
        inp.purpose,
        inp.has_explicit_consent,
    ) {
        SendDecision::DenyBlockedDndOrConsent
    } else if !inp.has_known_carrier_price {
        SendDecision::HoldNeedsCarrierPrice
    } else if inp.purpose == SendPurpose::Promo && inp.in_quiet_window {
        SendDecision::DeferQuietWindow
    } else {
        SendDecision::AllowSend
    }
}

/// Mirrors `Statera.Growth.agentUpdateDnd` (permanent opt-out can NEVER be cleared by an agent).
pub fn agent_update_dnd(current: DndStatus, target: DndStatus, _human_cosigned: bool) -> DndStatus {
    match current {
        DndStatus::Permanent => DndStatus::Permanent,
        _ => target,
    }
}

/// Mirrors `Statera.Growth.mergeDnd` (`permanent > active > inactive`).
pub fn merge_dnd(a: DndStatus, b: DndStatus) -> DndStatus {
    match (a, b) {
        (DndStatus::Permanent, _) | (_, DndStatus::Permanent) => DndStatus::Permanent,
        (DndStatus::Active, _) | (_, DndStatus::Active) => DndStatus::Active,
        (DndStatus::Inactive, DndStatus::Inactive) => DndStatus::Inactive,
    }
}

/// Mirrors `Statera.Growth.applySnapshotAsset`.
pub fn check_snapshot_version(
    dest_version: u64,
    expected_version: u64,
    explicit_override: bool,
) -> SnapshotOutcome {
    if dest_version > expected_version && !explicit_override {
        SnapshotOutcome::RejectedStaleVersion
    } else {
        SnapshotOutcome::Applied
    }
}

/// Clean-room portable vertical Snapshot blueprint (`ML-DSA-65` signable).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerticalSnapshotSpec {
    pub slug: String,
    pub version: u64,
    pub pipeline_name: String,
    pub stages: Vec<String>,
    pub default_workflow_name: String,
    pub default_workflow_trigger: String,
    pub default_workflow_max_visits: u64,
}

/// Built-in clean-room German Hospitality & Events vertical Snapshot preset.
pub fn hospitality_snapshot_preset() -> VerticalSnapshotSpec {
    VerticalSnapshotSpec {
        slug: "de-hospitality-venue".to_owned(),
        version: 1,
        pipeline_name: "Events & Banquets".to_owned(),
        stages: vec![
            "Anfrage".to_owned(),
            "Besichtigung".to_owned(),
            "Angebot".to_owned(),
            "Anzahlung".to_owned(),
            "Event".to_owned(),
            "Bewertung".to_owned(),
        ],
        default_workflow_name: "Missed-Call & Inquiry Follow-Up".to_owned(),
        default_workflow_trigger: "missed_call".to_owned(),
        default_workflow_max_visits: 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_invariants_match_lean_proofs() {
        assert!(!admit_workflow_edge(true, 0));
        assert!(admit_workflow_edge(true, 3));
        assert_eq!(eval_goto_step(3, 3).1, EnrollStepOutcome::StoppedBudget);
        assert!(!enroll_contact(false, true));

        // Permanent opt-out cannot be cleared by agent even with human co-sign
        assert_eq!(
            agent_update_dnd(DndStatus::Permanent, DndStatus::Inactive, true),
            DndStatus::Permanent
        );
        assert_eq!(merge_dnd(DndStatus::Inactive, DndStatus::Permanent), DndStatus::Permanent);

        // Missing promo consent -> blocked
        assert_eq!(
            evaluate_send_intent(SendPolicyInput {
                global_dnd: false,
                channel_dnd: DndStatus::Inactive,
                purpose: SendPurpose::Promo,
                has_explicit_consent: false,
                in_quiet_window: false,
                has_known_carrier_price: true,
            }),
            SendDecision::DenyBlockedDndOrConsent
        );
        // Unknown carrier cost -> held, never auto-sent
        assert_eq!(
            evaluate_send_intent(SendPolicyInput {
                global_dnd: false,
                channel_dnd: DndStatus::Inactive,
                purpose: SendPurpose::Transactional,
                has_explicit_consent: true,
                in_quiet_window: false,
                has_known_carrier_price: false,
            }),
            SendDecision::HoldNeedsCarrierPrice
        );
        // Quiet hours -> deferred once
        assert_eq!(
            evaluate_send_intent(SendPolicyInput {
                global_dnd: false,
                channel_dnd: DndStatus::Inactive,
                purpose: SendPurpose::Promo,
                has_explicit_consent: true,
                in_quiet_window: true,
                has_known_carrier_price: true,
            }),
            SendDecision::DeferQuietWindow
        );
        // Stale snapshot rejected
        assert_eq!(check_snapshot_version(3, 2, false), SnapshotOutcome::RejectedStaleVersion);
        assert_eq!(check_snapshot_version(3, 2, true), SnapshotOutcome::Applied);
    }
}
