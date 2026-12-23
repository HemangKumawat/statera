//! Pure `#![forbid(unsafe_code)]` safety & reset-window distribution kernel for
//! Statera's Opt-In Spare-AI-Credit Mega-Prompt Commons (`prompt-commons` Ring-1 module).
//!
//! Mirrors `proof/PromptCommonsSafety.lean` (17 kernel-checked theorems, 0 `sorryAx`) 1-to-1.
//! Zero credentials or API keys ever enter Statera: volunteers opt in with their reset
//! schedule and run claimed prompts strictly on their own device / local CLI / MCP agent.

use serde::{Deserialize, Serialize};

pub const DEFAULT_WINDOW_SEC: u64 = 86_400; // 24 hours (1 day before reset)
pub const DEFAULT_LEASE_SEC: u64 = 21_600; // 6-hour exclusive claim lease

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptSensitivity {
    #[serde(rename = "public_community")]
    PublicCommunity,
    InternalTeam,
    PersonalPii,
    Art9HealthBelief,
    #[serde(rename = "tier1_strict")]
    Tier1Strict,
}

impl PromptSensitivity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PublicCommunity => "public_community",
            Self::InternalTeam => "internal_team",
            Self::PersonalPii => "personal_pii",
            Self::Art9HealthBelief => "art9_health_belief",
            Self::Tier1Strict => "tier1_strict",
        }
    }

    /// Unknown labels fail closed to `Tier1Strict` (`tier1_strict`, blocked from commons).
    #[must_use]
    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "public_community" | "public" | "general" => Self::PublicCommunity,
            "internal_team" | "internal" => Self::InternalTeam,
            "personal_pii" | "pii" => Self::PersonalPii,
            "art9_health_belief" | "art9" => Self::Art9HealthBelief,
            _ => Self::Tier1Strict,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors Statera.PromptCommonsSafety.DonorPolicy 1-to-1"
)]
pub struct DonorPolicy {
    pub donor_id: u64,
    pub opted_in: bool,
    pub auto_distribute: bool,
    pub reset_at_sec: u64,
    pub window_sec: u64,
    pub used_in_cycle: u32,
    pub max_per_cycle: u32,
    pub allow_internal: bool,
    pub credentials_stored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptTaskState {
    pub requester_id: u64,
    pub sensitivity: PromptSensitivity,
    pub is_heavy: bool,
    pub lease_active: bool,
    pub lease_expires_sec: u64,
    pub completed: bool,
}

#[must_use]
pub const fn sensitivity_admissible(s: PromptSensitivity) -> bool {
    matches!(s, PromptSensitivity::PublicCommunity | PromptSensitivity::InternalTeam)
}

#[must_use]
pub const fn donor_policy_valid(d: &DonorPolicy) -> bool {
    !d.credentials_stored && d.window_sec > 0 && d.max_per_cycle > 0
}

#[must_use]
pub const fn in_reset_window(d: &DonorPolicy, now_sec: u64) -> bool {
    now_sec < d.reset_at_sec && (d.reset_at_sec - now_sec) <= d.window_sec
}

#[must_use]
pub const fn lease_expired(t: &PromptTaskState, now_sec: u64) -> bool {
    t.lease_active && t.lease_expires_sec <= now_sec
}

#[must_use]
pub const fn task_claimable(t: &PromptTaskState, now_sec: u64) -> bool {
    sensitivity_admissible(t.sensitivity)
        && !t.completed
        && (!t.lease_active || lease_expired(t, now_sec))
}

#[must_use]
pub const fn donor_allows_sensitivity(d: &DonorPolicy, s: PromptSensitivity) -> bool {
    match s {
        PromptSensitivity::PublicCommunity => true,
        PromptSensitivity::InternalTeam => d.allow_internal,
        _ => false,
    }
}

/// Mirrors `Statera.PromptCommonsSafety.canAutoAssign` 1-to-1.
#[must_use]
pub const fn can_auto_assign(d: &DonorPolicy, t: &PromptTaskState, now_sec: u64) -> bool {
    donor_policy_valid(d)
        && d.opted_in
        && d.auto_distribute
        && in_reset_window(d, now_sec)
        && d.used_in_cycle < d.max_per_cycle
        && d.donor_id != t.requester_id
        && task_claimable(t, now_sec)
        && donor_allows_sensitivity(d, t.sensitivity)
}

/// Manual volunteer pick-up allowed anytime an opted-in donor explicitly clicks Claim
/// (still strictly enforcing sensitivity air-gap, zero stored credentials, and lease exclusivity).
#[must_use]
pub const fn can_manual_claim(d: &DonorPolicy, t: &PromptTaskState, now_sec: u64) -> bool {
    donor_policy_valid(d)
        && d.opted_in
        && task_claimable(t, now_sec)
        && donor_allows_sensitivity(d, t.sensitivity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn donor() -> DonorPolicy {
        DonorPolicy {
            donor_id: 42,
            opted_in: true,
            auto_distribute: true,
            reset_at_sec: 100_000,
            window_sec: DEFAULT_WINDOW_SEC,
            used_in_cycle: 0,
            max_per_cycle: 3,
            allow_internal: false,
            credentials_stored: false,
        }
    }

    fn task() -> PromptTaskState {
        PromptTaskState {
            requester_id: 7,
            sensitivity: PromptSensitivity::PublicCommunity,
            is_heavy: true,
            lease_active: false,
            lease_expires_sec: 0,
            completed: false,
        }
    }

    #[test]
    fn enforces_24h_reset_window_and_sensitivity_air_gap() {
        let d = donor();
        let t = task();
        // 22.2h before reset -> allowed!
        assert!(can_auto_assign(&d, &t, 20_000));
        // 25h before reset -> too early, blocked!
        assert!(!can_auto_assign(&d, &t, 10_000));
        // After reset -> blocked!
        assert!(!can_auto_assign(&d, &t, 100_000));
        // Tier-1 strict / Art. 9 / PII -> always blocked!
        for s in [
            PromptSensitivity::Tier1Strict,
            PromptSensitivity::Art9HealthBelief,
            PromptSensitivity::PersonalPii,
        ] {
            let mut bad = t;
            bad.sensitivity = s;
            assert!(!can_auto_assign(&d, &bad, 20_000));
            assert!(!can_manual_claim(&d, &bad, 20_000));
        }
        // Stored credentials -> always refused!
        let mut bad_d = d;
        bad_d.credentials_stored = true;
        assert!(!can_auto_assign(&bad_d, &t, 20_000));
        // No self-bounce!
        let mut self_d = d;
        self_d.donor_id = 7;
        assert!(!can_auto_assign(&self_d, &t, 20_000));
        // Active lease blocks double-claim; expired lease re-opens!
        let mut leased = t;
        leased.lease_active = true;
        leased.lease_expires_sec = 25_000;
        assert!(!can_auto_assign(&d, &leased, 20_000));
        assert!(can_auto_assign(&d, &leased, 25_000));
    }
}
