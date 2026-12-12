//! AUTO-GENERATED from `specifications/hgb_consolidation.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: German HGB Sec. 290 / Sec. 311 Multi-Entity Consolidation Control Gate (excludes minority associates).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub majority_bps: u64,
    pub associate_min_bps: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub is_parent: bool,
    pub voting_share_bps: u64,
    pub has_control_agreement: bool,
    pub counterparty_controlled: bool,
    pub amount_minor: u64,
}

pub const fn params_valid(p: &Parameters) -> bool {
    (p.majority_bps == 5000_u64) && (p.associate_min_bps == 2000_u64)
}

pub const fn state_valid(u: &State) -> bool {
    u.voting_share_bps <= 10_000_u64
}

pub const fn is_controlled_subsidiary(p: &Parameters, u: &State) -> bool {
    !u.is_parent && ((u.voting_share_bps > p.majority_bps) || u.has_control_agreement)
}

pub const fn is_associate(p: &Parameters, u: &State) -> bool {
    !u.is_parent && (u.voting_share_bps <= p.majority_bps) && !u.has_control_agreement && (u.voting_share_bps >= p.associate_min_bps)
}

pub const fn is_line_by_line_consolidated(p: &Parameters, u: &State) -> bool {
    u.is_parent || ((u.voting_share_bps > p.majority_bps) || u.has_control_agreement)
}

pub const fn can_eliminate_intercompany(p: &Parameters, u: &State) -> bool {
    (u.amount_minor > 0_u64) && ((u.is_parent || ((u.voting_share_bps > p.majority_bps) || u.has_control_agreement)) && u.counterparty_controlled)
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn hgb_consolidation_spec_witnesses() {
        let p = Parameters { majority_bps: 5000, associate_min_bps: 2000 };
        let u = State { is_parent: false, voting_share_bps: 2900, has_control_agreement: false, counterparty_controlled: true, amount_minor: 50_000 };
        assert!(!is_line_by_line_consolidated(&p, &u));
        let p = Parameters { majority_bps: 5000, associate_min_bps: 2000 };
        let u = State { is_parent: false, voting_share_bps: 2900, has_control_agreement: false, counterparty_controlled: true, amount_minor: 50_000 };
        assert!(is_associate(&p, &u));
        let p = Parameters { majority_bps: 5000, associate_min_bps: 2000 };
        let u = State { is_parent: false, voting_share_bps: 10_000, has_control_agreement: false, counterparty_controlled: true, amount_minor: 50_000 };
        assert!(can_eliminate_intercompany(&p, &u));
    }
}
