# Statera Modularity Architecture

Statera ships as a single `#![forbid(unsafe_code)]` Rust binary with strict three-layer isolation so organizations enable only the capabilities they use without runtime monkey-patching or breaking upgrades.

## Layer 1 — Core Spine (`1` Always-On Module, Formally Verified)
- **Owns:** Passkey WebAuthn + TOTP step-up authentication, policy-enforced role access, multi-entity legal structures (HGB § 290/§ 311), `SKR03`/`SKR04`/`SKR42`/`Drittmittel` double-entry ledger, Open Banking (`CAMT.053`, `MT940`, `SEPA pain.001`), auto-sorting GoBD Document Vault, Contacts spine, tamper-evident signed audit chain, and key-separated encrypted Disaster Recovery backups.
- **Invariant:** No optional module or extension pack can mutate Core Spine tables or bypass posted-move immutability.

## Layer 2 — `30` Toggleable Workspace Modules
- Enabled or disabled per legal entity via `statera module enable|disable|profile` or the **App Store** UI.
- Enforced server-side across HTTP REST (`/api/v2/*`, `/api/v3/*`), `/json/2/{model}/{method}`, SSE, MCP tools, and navigation routes.
- **15 One-Click Organization Profiles:** `hospitality-starter`, `hospitality-de`, `ghost-kitchen-de`, `fine-dining-de`, `ngo-verein-de`, `ngo-international`, `community-chapter-de`, `university-lab-de`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`, `community-custom`, and `minimal-books`.
- **Declarative Domain Vocabulary Overlays:** Each profile projects native navigation titles (`route_labels`) over the shared core so one binary fits a restaurant, nonprofit, research lab, agency, or holding group without code forks.

## Layer 3 — Installable / Removable Extension Packs (`x_*` & Sandboxed WASM)
- **50 Signed Extension Packs** (`cartridges/registry.toml` + `cartridges/removed.toml` + `cartridges/revoked.toml`): stored in `installed_cartridges` and namespaced `x_*` `custom_objects`; removal cleans up orphaned models while preserving GoBD history.
- **15 German Bank Drivers** (`cartridges/banks/*/bank.toml`): IBAN/BLZ auto-detection, HTTPS-only endpoint validation, and optional local AqBanking/Hibiscus bridge (`deploy/bridges/aqbanking_bridge.py`).
- **16 BYO-AI & Service Connectors** (`cartridges/services/*/service.toml`): connect local CLI logins, local `Ollama`, or BYO keys stored in external `0600` vaults.
- **15 Declarative Workflows** (`cartridges/workflows/*.toml`): hot-reloadable event-driven automation with loop and consent guards.
