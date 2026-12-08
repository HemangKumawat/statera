//! `statera-store` — Single-writer `SQLite` WAL ledger/inventory persistence,
//! German `GoBD`/DATEV/`XRechnung`/CAMT.053 compliance, and `Pons` Tier-1 pack compiler.

pub mod db;
pub mod german;
pub mod pons;
pub mod seed;
pub mod slice2;
pub mod slice34;
pub mod slice5;
pub mod slice6;
pub mod slice7;
pub mod slice8;
pub mod slice9;
pub mod slice10;
