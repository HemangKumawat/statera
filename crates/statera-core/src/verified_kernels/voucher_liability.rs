//! AUTO-GENERATED from `specifications/voucher_liability.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: Hospitality Gift Voucher Deferred-Liability Conservation (SKR03 1718 Mehrzweckgutschein).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub amount_minor: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub balance_minor: u64,
}

pub const fn params_valid(_p: &Parameters) -> bool {
    true
}

pub const fn state_valid(_u: &State) -> bool {
    true
}

pub const fn can_issue(p: &Parameters, _u: &State) -> bool {
    p.amount_minor > 0_u64
}

pub const fn can_redeem(p: &Parameters, u: &State) -> bool {
    (p.amount_minor > 0_u64) && (p.amount_minor <= u.balance_minor)
}

pub const fn redeem_balance(p: &Parameters, u: &State) -> u64 {
    if (p.amount_minor > 0_u64) && (p.amount_minor <= u.balance_minor) { u.balance_minor.saturating_sub(p.amount_minor) } else { u.balance_minor }
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn voucher_liability_spec_witnesses() {
        let p = Parameters { amount_minor: 0 };
        let u = State { balance_minor: 0 };
        assert!(!can_issue(&p, &u));
        let p = Parameters { amount_minor: 6000 };
        let u = State { balance_minor: 5000 };
        assert!(!can_redeem(&p, &u));
        let p = Parameters { amount_minor: 2000 };
        let u = State { balance_minor: 5000 };
        assert_eq!(redeem_balance(&p, &u), 3000);
    }
}
