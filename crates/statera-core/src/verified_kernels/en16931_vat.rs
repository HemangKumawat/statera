//! AUTO-GENERATED from `specifications/en16931_vat.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: EN 16931 Document-Level Half-Up VAT Conservation (shared by XRechnung, Ledger & UStVA).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub rate_bps: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub net_minor: u64,
}

pub const fn params_valid(p: &Parameters) -> bool {
    p.rate_bps <= 10_000_u64
}

pub const fn state_valid(_u: &State) -> bool {
    true
}

pub fn bucket_vat(p: &Parameters, u: &State) -> u64 {
    u64::try_from(u128::from(u.net_minor).saturating_mul(u128::from(p.rate_bps)).saturating_add(5000_u128) / 10_000_u128).unwrap_or(u64::MAX)
}

pub fn gross_with_vat(p: &Parameters, u: &State) -> u64 {
    u64::try_from(u128::from(u.net_minor).saturating_add(u128::from(u.net_minor).saturating_mul(u128::from(p.rate_bps)).saturating_add(5000_u128) / 10_000_u128)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn en16931_vat_spec_witnesses() {
        let p = Parameters { rate_bps: 1900 };
        let u = State { net_minor: 10_000 };
        assert_eq!(bucket_vat(&p, &u), 1900);
        let p = Parameters { rate_bps: 700 };
        let u = State { net_minor: 1000 };
        assert_eq!(bucket_vat(&p, &u), 70);
        let p = Parameters { rate_bps: 0 };
        let u = State { net_minor: 5000 };
        assert_eq!(bucket_vat(&p, &u), 0);
        let p = Parameters { rate_bps: 1900 };
        let u = State { net_minor: 10_000 };
        assert_eq!(gross_with_vat(&p, &u), 11_900);
    }
}
