//! AUTO-GENERATED from `specifications/arbzg_minijob.toml` by `scripts/lanyon_synth.py`.
//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.
// Spec summary: German Sec. 3/4/5 ArbZG Break/Max-Shift, Sec. 17 MiLoG & Sec. 8 SGB IV Cross-Entity Minijob Kernel.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameters {
    pub minijob_cap_minor: u64,
    pub hospitality_rest_exception: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub net_work_mins: u64,
    pub break_mins: u64,
    pub rest_mins: u64,
    pub days_lag: u64,
    pub total_monthly_minor: u64,
}

pub const fn params_valid(p: &Parameters) -> bool {
    p.minijob_cap_minor > 0_u64
}

pub const fn state_valid(_u: &State) -> bool {
    true
}

pub const fn required_break_mins(_p: &Parameters, u: &State) -> u64 {
    if u.net_work_mins > 540_u64 { 45_u64 } else if u.net_work_mins > 360_u64 { 30_u64 } else { 0_u64 }
}

pub const fn min_rest_mins(p: &Parameters, _u: &State) -> u64 {
    if p.hospitality_rest_exception { 600_u64 } else { 660_u64 }
}

pub const fn shift_compliant(p: &Parameters, u: &State) -> bool {
    (u.net_work_mins <= 600_u64) && ((u.break_mins >= if u.net_work_mins > 540_u64 { 45_u64 } else if u.net_work_mins > 360_u64 { 30_u64 } else { 0_u64 }) && ((u.rest_mins >= if p.hospitality_rest_exception { 600_u64 } else { 660_u64 }) && (u.days_lag <= 7_u64)))
}

pub const fn minijob_breached(p: &Parameters, u: &State) -> bool {
    u.total_monthly_minor > p.minijob_cap_minor
}

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn arbzg_minijob_spec_witnesses() {
        let p = Parameters { minijob_cap_minor: 55_600, hospitality_rest_exception: true };
        let u = State { net_work_mins: 570, break_mins: 45, rest_mins: 600, days_lag: 1, total_monthly_minor: 40_000 };
        assert_eq!(required_break_mins(&p, &u), 45);
        let p = Parameters { minijob_cap_minor: 55_600, hospitality_rest_exception: true };
        let u = State { net_work_mins: 610, break_mins: 45, rest_mins: 660, days_lag: 1, total_monthly_minor: 40_000 };
        assert!(!shift_compliant(&p, &u));
        let p = Parameters { minijob_cap_minor: 55_600, hospitality_rest_exception: true };
        let u = State { net_work_mins: 240, break_mins: 0, rest_mins: 720, days_lag: 1, total_monthly_minor: 58_000 };
        assert!(minijob_breached(&p, &u));
    }
}
