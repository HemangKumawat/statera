//! `statera-core` — Pure, `#![forbid(unsafe_code)]`, Lean-4-mirrored domain kernel.
//!
//! Every transition function in this crate mirrors its corresponding proof module
//! in `proof/*.lean` 1-to-1 and is differentially verified against `proof/Oracle.lean`.

pub mod agent_gate;
pub mod attribution;
pub mod bank_drivers;
pub mod banking;
pub mod commerce;
pub mod connectors;
pub mod delivery;
pub mod docvault;
pub mod enterprise_math;
pub mod extensions;
pub mod german_tax;
pub mod ghl_parity;
pub mod growth;
pub mod hospitality;
pub mod idempotency;
pub mod inventory;
pub mod ledger;
pub mod modules;
pub mod omarchy_workflows;
pub mod operations;
pub mod passkey_hospitality;
pub mod pons_inspect;
pub mod pos;
pub mod reconcile;
pub mod security;
pub mod service_connectors;
pub mod support_desk;
pub mod tax_audit;
pub mod transports;
pub mod valuation;
pub mod wasm_ext;

pub type CompanyId = u64;
pub type AccountId = u64;
pub type PeriodId = u64;
pub type LocationId = u64;
pub type ProductId = u64;
pub type MinorUnits = u64;
pub type Qty = u64;
