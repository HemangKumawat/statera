//! AUTO-GENERATED from `specifications/agent_spend_gate.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: AgentGate Post-Quantum Delegation, Spend-Ceiling & Human Co-Sign Safety Kernel.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub max_auto_commit_minor: u64,
    pub allow_live_commit: bool,
}

#[expect(clippy::struct_excessive_bools, reason = "auto-synthesized 1:1 mirror of Lean State structure")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub revoked: bool,
    pub company_allowed: bool,
    pub model_allowed: bool,
    pub mutates_locked_record: bool,
    pub simulate_only: bool,
    pub amount_minor: u64,
    pub human_cosigned: bool,
}

pub const fn params_valid(_p: &Parameters) -> bool {
    true
}

pub const fn state_valid(_u: &State) -> bool {
    true
}

pub const fn needs_human_cosign(p: &Parameters, u: &State) -> bool {
    (u.amount_minor > p.max_auto_commit_minor) && !u.human_cosigned
}

pub const fn can_commit_live(p: &Parameters, u: &State) -> bool {
    !u.revoked && u.company_allowed && u.model_allowed && !u.mutates_locked_record && !u.simulate_only && p.allow_live_commit && ((u.amount_minor <= p.max_auto_commit_minor) || u.human_cosigned)
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn agent_spend_gate_spec_witnesses() {
        let p = Parameters { max_auto_commit_minor: 50_000, allow_live_commit: true };
        let u = State { revoked: false, company_allowed: true, model_allowed: true, mutates_locked_record: false, simulate_only: false, amount_minor: 75_000, human_cosigned: false };
        assert!(needs_human_cosign(&p, &u));
        let p = Parameters { max_auto_commit_minor: 50_000, allow_live_commit: true };
        let u = State { revoked: false, company_allowed: true, model_allowed: true, mutates_locked_record: false, simulate_only: false, amount_minor: 75_000, human_cosigned: false };
        assert!(!can_commit_live(&p, &u));
        let p = Parameters { max_auto_commit_minor: 50_000, allow_live_commit: true };
        let u = State { revoked: false, company_allowed: true, model_allowed: true, mutates_locked_record: false, simulate_only: false, amount_minor: 75_000, human_cosigned: true };
        assert!(can_commit_live(&p, &u));
    }
}
