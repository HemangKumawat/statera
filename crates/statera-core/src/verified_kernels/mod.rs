//! Lanyon-style Spec-Synthesized Verified Rust Kernels.
//! AUTO-GENERATED from `specifications/*.toml` by `scripts/lanyon_synth.py`.
//! Every kernel here has a 1:1 Lean 4 proof in `proof/generated/*.lean` synthesized
//! from the exact same AST and verified drift-free by `proof/check.sh` and CI.

pub mod agent_spend_gate;
pub mod arbzg_minijob;
pub mod en16931_vat;
pub mod hgb_consolidation;
pub mod interval_booking;
pub mod voucher_liability;

pub const VERIFIED_SPEC_COUNT: usize = 6;
