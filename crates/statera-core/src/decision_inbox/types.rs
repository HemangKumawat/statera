//! Types and strict fail-closed parsers for Statera's Lean-4-proved Decision Inbox.

use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoClass {
    Local,
    Compensate,
    Irreversible,
}

impl UndoClass {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Compensate => "compensate",
            Self::Irreversible => "irreversible",
        }
    }

    /// Unknown strings fail closed to `Irreversible`.
    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "local" => Self::Local,
            "compensate" => Self::Compensate,
            _ => Self::Irreversible,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyFloor {
    Open,
    ExternalSend,
    Financial,
    Destructive,
    Privilege,
    #[serde(rename = "tier1_strict")]
    Tier1Strict,
    Art9,
    Unknown,
}

impl SafetyFloor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::ExternalSend => "external_send",
            Self::Financial => "financial",
            Self::Destructive => "destructive",
            Self::Privilege => "privilege",
            Self::Tier1Strict => "tier1_strict",
            Self::Art9 => "art9",
            Self::Unknown => "unknown",
        }
    }

    /// Unknown floor labels fail closed to `SafetyFloor::Unknown`.
    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "open" => Self::Open,
            "external_send" | "externalsend" => Self::ExternalSend,
            "financial" => Self::Financial,
            "destructive" => Self::Destructive,
            "privilege" => Self::Privilege,
            "tier1_strict" | "tier1" => Self::Tier1Strict,
            "art9" => Self::Art9,
            _ => Self::Unknown,
        }
    }

    /// Fixed severity order inside Lane 0 (taste columns never enter this order).
    pub const fn severity_rank(self) -> u8 {
        match self {
            Self::Unknown => 8,
            Self::Art9 => 7,
            Self::Tier1Strict => 6,
            Self::Financial => 5,
            Self::Privilege => 4,
            Self::Destructive => 3,
            Self::ExternalSend => 2,
            Self::Open => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionVerdict {
    Approve,
    ApproveEdit,
    Defer,
    Reject,
    Delegate,
    LearnSimilar,
}

impl DecisionVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::ApproveEdit => "approve_edit",
            Self::Defer => "defer",
            Self::Reject => "reject",
            Self::Delegate => "delegate",
            Self::LearnSimilar => "learn_similar",
        }
    }

    pub fn parse_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "approve" | "accept" => Some(Self::Approve),
            "approve_edit" | "edit" | "response" => Some(Self::ApproveEdit),
            "defer" | "snooze" => Some(Self::Defer),
            "reject" | "decline" | "ignore" => Some(Self::Reject),
            "delegate" | "hand_off" => Some(Self::Delegate),
            "learn_similar" | "auto_handle_similar" => Some(Self::LearnSimilar),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleBand {
    Prompt,
    Auto,
}

impl RuleBand {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Auto => "auto",
        }
    }

    pub fn parse_strict(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("auto") {
            Self::Auto
        } else {
            Self::Prompt
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxPack {
    Personal,
    #[serde(rename = "community")]
    Community,
    Hospitality,
    Lab,
}

impl InboxPack {
    pub fn from_profile_id(profile_id: &str) -> Self {
        let p = profile_id.trim().to_ascii_lowercase();
        if p.contains("community") || p.contains("ngo") {
            Self::Community
        } else if p.contains("hosp") || p.contains("gastro") || p.contains("hotel") {
            Self::Hospitality
        } else if p.contains("lab") || p.contains("science") || p.contains("uni") {
            Self::Lab
        } else {
            Self::Personal
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Community => "community",
            Self::Hospitality => "hospitality",
            Self::Lab => "lab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionSource {
    AgentTool,
    StewardEnroll,
    BaselineRefine,
    #[serde(rename = "commitment_due")]
    CommitmentDue,
    PromiseDue,
    MessageDraft,
    Sepa,
    CalendarConflict,
    ReleaseCandidate,
    UnknownSource,
}

impl DecisionSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentTool => "agent_tool",
            Self::StewardEnroll => "steward_enroll",
            Self::BaselineRefine => "baseline_refine",
            Self::CommitmentDue => "commitment_due",
            Self::PromiseDue => "promise_due",
            Self::MessageDraft => "message_draft",
            Self::Sepa => "sepa",
            Self::CalendarConflict => "calendar_conflict",
            Self::ReleaseCandidate => "release_candidate",
            Self::UnknownSource => "unknown_source",
        }
    }

    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "agent_tool" | "agent" => Self::AgentTool,
            "steward_enroll" | "steward" => Self::StewardEnroll,
            "baseline_refine" | "baseline" => Self::BaselineRefine,
            "commitment_due" => Self::CommitmentDue,
            "promise_due" | "promise" => Self::PromiseDue,
            "message_draft" | "email_draft" | "whatsapp_draft" => Self::MessageDraft,
            "sepa" | "payment" | "expense" => Self::Sepa,
            "calendar_conflict" | "calendar" => Self::CalendarConflict,
            "release_candidate" | "consolidation" | "pr_review" => Self::ReleaseCandidate,
            _ => Self::UnknownSource,
        }
    }

    /// Fixed baseline impact (basis points 0..10000), never altered by taste.
    pub const fn default_impact_bp(self) -> u16 {
        match self {
            Self::Sepa => 9_500,
            Self::StewardEnroll => 8_000,
            Self::MessageDraft => 7_000,
            Self::ReleaseCandidate => 6_500,
            Self::PromiseDue => 6_000,
            Self::BaselineRefine => 5_000,
            Self::AgentTool | Self::CalendarConflict => 4_000,
            Self::CommitmentDue => 3_000,
            Self::UnknownSource => 9_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftVerb {
    KeepLocal,
    CloudComplete,
    Send,
    Pay,
    SetRole,
    Delete,
    MoveEvent,
    Snooze,
    CompleteVow,
    ApplyLocal,
}

impl DraftVerb {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KeepLocal => "keep_local",
            Self::CloudComplete => "cloud_complete",
            Self::Send => "send",
            Self::Pay => "pay",
            Self::SetRole => "set_role",
            Self::Delete => "delete",
            Self::MoveEvent => "move_event",
            Self::Snooze => "snooze",
            Self::CompleteVow => "complete_vow",
            Self::ApplyLocal => "apply_local",
        }
    }

    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cloud_complete" => Self::CloudComplete,
            "send" => Self::Send,
            "pay" => Self::Pay,
            "set_role" => Self::SetRole,
            "delete" => Self::Delete,
            "move_event" => Self::MoveEvent,
            "snooze" => Self::Snooze,
            "complete_vow" => Self::CompleteVow,
            "apply_local" => Self::ApplyLocal,
            _ => Self::KeepLocal,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "mirrors DecisionInboxSafety.Marks 1-to-1")]
pub struct SafetyMarks {
    pub t1: bool,
    pub art9: bool,
    pub destructive: bool,
    pub privilege: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionItem {
    pub company_id: u64,
    pub actor_id: u64,
    pub floor: SafetyFloor,
    pub undo: UndoClass,
    pub confidence_bp: u16,
    pub urgency_bp: u16,
    pub payload_hash: u64,
    pub key_hash: u64,
    pub t1_marked: bool,
    pub art9_marked: bool,
    pub has_inverse: bool,
    pub draft: DraftVerb,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TasteRule {
    pub company_id: u64,
    pub actor_id: u64,
    pub floor_at_learn: SafetyFloor,
    pub band: RuleBand,
    pub action: DecisionVerdict,
    pub specificity: u8,
    pub support: u32,
    pub contradict: u32,
    pub applies: u32,
    pub max_applies: u32,
    pub born_from_auto: bool,
    pub quarantined: bool,
    pub match_hash: u64,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OwnerSwitch {
    pub external_send_until: u64,
}

