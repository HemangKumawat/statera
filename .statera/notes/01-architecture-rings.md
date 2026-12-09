# Mini-Note 01 — Architecture & Crate Map

Statera is a **DHH Majestic Monolith** (one static ~20 MB Rust binary + embedded React UI + SQLite WAL / optional Postgres) with **Omarchy-style Ring 0/1/2 modularity**:

| Crate / Path | Responsibility | Rules |
|---|---|---|
| `proof/*.lean` | 30 Lean 4 modules, 210 theorems (`0 sorryAx`) | Source of truth for accounting, VAT, overlap, RBAC, PQC, WASM invariants |
| `crates/statera-core` | Pure domain logic (`ledger`, `pos`, `modules`, `bank_drivers`, `service_connectors`, `ghl_parity`, `wasm_ext`) | Zero IO, zero SQLite, mirrors Lean 4 theorems |
| `crates/statera-pqc` | NIST FIPS 204 `ML-DSA-65`, `X25519MLKEM768` TLS 1.3, `age1pq1`, Argon2id, WebAuthn | `#![forbid(unsafe_code)]`, external `0600` key separation |
| `crates/statera-store` | Single-writer SQLite WAL + migrations + domain slices (`slice2..10`, `modules_store`, `ops_pulse`, `bank_drivers_store`, `connectors_store`) | Atomic `TransactionBehavior::Immediate` for state transitions |
| `crates/statera-cli` | HTTP server (Axum), CLI (`serve`, `doctor`, `module`, `verify`, `backup`, `migrate`), stdio MCP | Embeds `ui/app/dist/` via `build.rs` |
| `cartridges/` | Distributable `ML-DSA-65`-signed packs: starter profiles, `banks/<slug>/bank.toml`, `services/<slug>/service.toml` | Zero PII; fetched over HTTPS with signature verification |
| `ui/app/src/` | React + Vite TypeScript UI (Chalk/Obsidian, EN/DE/HI/AR RTL, `ink.js`, dynamic module sidebar) | Every file `<= 500 LOC`; verify with `i18n_check.mjs` + Chrome CDP |
