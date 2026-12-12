//! AUTO-GENERATED from `specifications/interval_booking.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: Half-Open [start, end) Cross-Entity Physical-Space, Banquet, Hotel & Rental Overlap Kernel.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub same_company: bool,
    pub same_asset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub start_a: u64,
    pub end_a: u64,
    pub start_b: u64,
    pub end_b: u64,
}

pub const fn params_valid(_p: &Parameters) -> bool {
    true
}

pub const fn state_valid(u: &State) -> bool {
    (u.start_a < u.end_a) && (u.start_b < u.end_b)
}

pub const fn interval_valid(_p: &Parameters, u: &State) -> bool {
    u.start_a < u.end_a
}

pub const fn intervals_overlap(p: &Parameters, u: &State) -> bool {
    p.same_company && (p.same_asset && ((u.start_a < u.end_b) && (u.end_a > u.start_b)))
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn interval_booking_spec_witnesses() {
        let p = Parameters { same_company: true, same_asset: true };
        let u = State { start_a: 1000, end_a: 2000, start_b: 2000, end_b: 3000 };
        assert!(!intervals_overlap(&p, &u));
        let p = Parameters { same_company: true, same_asset: true };
        let u = State { start_a: 1000, end_a: 2000, start_b: 1500, end_b: 2500 };
        assert!(intervals_overlap(&p, &u));
    }
}
