# Operator Note 01 — Architecture & Crate Map

Statera is a **single-binary Rust platform** (one static ~31 MB binary + embedded React UI + SQLite WAL / optional Postgres) with **three-layer modularity** (Core Spine, Toggleable First-Party Modules, and Sandboxed Extension Packs):

| Crate / Path | Responsibility | Rules |
|---|---|---|
| `proof/` | 55 formally verified proof modules (`48` core + `6` spec-synthesized + differential oracle), 527 theorems (`594`-vector differential oracle) | Source of truth for accounting, VAT, overlap, access control, signing, and sandbox invariants |
| `crates/statera-core` | Pure domain logic (`ledger`, `pos`, `modules`, `bank_drivers`, `service_connectors`, `growth_parity`, `wasm_ext`) | Zero IO, zero SQLite, mirrors formal proof invariants |
| Crypto & Signing crate | Cryptographic signing, hybrid TLS 1.3, encrypted backups, Argon2id, WebAuthn | `#![forbid(unsafe_code)]`, external `0600` key separation |
| `crates/statera-store` | Single-writer SQLite WAL + migrations + domain slices (`slice2..10`, `modules_store`, `ops_pulse`, `bank_drivers_store`, `connectors_store`) | Atomic `TransactionBehavior::Immediate` for state transitions |
| `crates/statera-cli` | HTTP server (Axum), CLI (`serve`, `doctor`, `module`, `verify`, `backup`, `migrate`), stdio MCP | Embeds `ui/app/dist/` via `build.rs` |
| `cartridges/` | Distributable signed extension packs: starter profiles, `banks/<slug>/bank.toml`, `services/<slug>/service.toml` | Zero PII; fetched over HTTPS with signature verification |
| `ui/app/src/` | React + Vite TypeScript UI (Chalk/Obsidian, EN/DE/HI/AR RTL, `ink.js`, dynamic module sidebar) | Every file `<= 500 LOC`; verify with `i18n_check.mjs` + headless Chromium |
