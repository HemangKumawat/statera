//! `statera-core` — Pure, `#![forbid(unsafe_code)]`, Lean-4-mirrored domain kernel.
//!
//! Every transition function in this crate mirrors its corresponding proof module
//! in `proof/*.lean` 1-to-1 and is differentially verified against `proof/Oracle.lean`.

pub mod agent_gate;
pub mod agent_manifest;
pub mod attribution;
pub mod bank_drivers;
pub mod banking;
pub mod calm_mail;
pub mod cartridge_registry;
pub mod commerce;
pub mod connectors;
pub mod consolidation_release;
pub mod decision_inbox;
pub mod delivery;
pub mod docvault;
pub mod enterprise_math;
pub mod extensions;
pub mod forge_control;
pub mod german_tax;
pub mod ghl_parity;
pub mod google_sso;
pub mod growth;
pub mod gutschein_revenue;
pub mod hospitality;
pub mod idempotency;
pub mod inventory;
pub mod ledger;
pub mod mail_sanitize;
pub mod meeting_crm;
pub mod modules;
pub mod ngo;
pub mod omarchy_workflows;
pub mod operations;
pub mod ota_update;
pub mod passkey_hospitality;
pub mod pons_inspect;
pub mod pos;
pub mod prompt_commons;
pub mod reconcile;
pub mod remote_desk_kvm;
pub mod science_autosort;
pub mod security;
pub mod sentiment;
pub mod service_connectors;
pub mod staff_diagnostics;
pub mod statutory_rules;
pub mod support_desk;
pub mod tax_audit;
pub mod transports;
pub mod valuation;
pub mod verified_kernels;
pub mod wasm_ext;
pub mod workspace_studio;

pub type CompanyId = u64;
pub type AccountId = u64;
pub type PeriodId = u64;
pub type LocationId = u64;
pub type ProductId = u64;
pub type MinorUnits = u64;
pub type Qty = u64;

/// Single source of truth for Statera's kernel-checked Lean 4 verification suite
/// (matches `bash proof/check.sh`: 48 core + 6 Lanyon spec-synthesized + `Oracle.lean` = 55 modules, 515 theorems).
pub const LANYON_VERIFIED_SPECS: usize = verified_kernels::VERIFIED_SPEC_COUNT;
pub const LEAN_SPEC_MODULES: usize = 54;
pub const LEAN_PROOF_MODULES: usize = 55;
pub const LEAN_THEOREMS: usize = 515;
pub const LEAN_ORACLE_VECTORS: usize = 131;
