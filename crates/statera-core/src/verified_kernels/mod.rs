//! Spec-Synthesized Verified Rust Kernels.
//! AUTO-GENERATED from `specifications/*.toml` by `scripts/spec_synth.py`.
//! Every kernel here has a 1:1 formal proof in `proof/generated/` synthesized
//! from the exact same AST and verified drift-free by `proof/check.sh` and CI.

pub mod agent_spend_gate;
pub mod arbzg_minijob;
pub mod en16931_vat;
pub mod hgb_consolidation;
pub mod interval_booking;
pub mod voucher_liability;

pub const VERIFIED_SPEC_COUNT: usize = 6;
