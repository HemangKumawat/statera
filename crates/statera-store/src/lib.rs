//! `statera-store` — Single-writer `SQLite` WAL ledger/inventory persistence,
//! persistent WAL reader/writer pool, real `Argon2id` + `WebAuthn` auth,
//! German `GoBD`/DATEV/`XRechnung`/CAMT.053 compliance, and `Pons` Tier-1 pack compiler.

pub mod auth;
pub mod bank_drivers_store;
pub mod banking_rails;
pub mod blackbox_store;
pub mod bridges;
pub mod calm_mail_store;
pub mod compliance;
pub mod connectors_store;
pub mod ontology_rules;
pub mod cutover;
pub mod dag;
pub mod db;
pub mod delivery_store;
pub mod edge_hr;
pub mod edge_ops_store;
pub mod enterprise_acct;
pub mod ext_wasm;
pub mod german;
pub mod growth_v4;
pub mod migrate_odoo;
pub mod modules_store;
pub mod omarchy_workflows_store;
pub mod ops;
pub mod ops_pulse;
pub mod pg_serializable;
pub mod pons;
pub mod pool;
pub mod reputation_store;
mod schema;
pub mod seed;
pub mod slice2;
pub mod slice34;
pub mod slice5;
pub mod slice6;
pub mod slice7;
pub mod slice8;
pub mod slice9;
pub mod slice10;
pub mod social_autopilot_store;
pub mod support_desk;
pub mod transports;
pub mod tse;
pub mod vault_pq;
pub mod wms_mrp;
pub mod zenchef_store;
