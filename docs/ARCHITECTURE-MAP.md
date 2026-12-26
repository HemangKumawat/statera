# Statera Architecture Map (`v0.16.0`)

## Workspace Crates (`#![forbid(unsafe_code)]`, all files <= 500 LOC)
- `crates/statera-core/` — Pure, IO-free business kernels (double-entry ledger, EN 16931 VAT conservation, FIFO/AVCO inventory, German tax & statutory rules, passkey auto-seal, policy-enforced role access, module graph, WASM capability verifier, workflow evaluator, and spec-synthesized verified kernels).
- Cryptography crate — Cryptographic primitives: mandatory TLS 1.3 transport, modern cryptographic signatures over `SHA3-256` append-only audit chains, release signature verification, WebAuthn/Argon2id/TOTP verification, and hybrid encrypted disaster-recovery archive helpers.
- `crates/statera-store/` — SQLite WAL persistence (plus optional PostgreSQL 16+ `SERIALIZABLE` parity via `--features postgres`), atomic transactions, 38-column `DATEV EXTF v700` DUO, `GoBD Z3` IDEA, `ELSTER` XML, `XRechnung 3.0.2` / `ZUGFeRD 2.3`, 3-stage DIN 5008 Mahnung, `BSI TSE` / `DSFinV-K 2.3`, GoBD Document Vault, and module/extension persistence.
- `crates/statera-cli/` — Unified single-binary server (`axum`), CLI (`clap`), `/json/2/` CRUD API, 82-tool + 8-resource MCP server (stdio + HTTP), Tantivy global search (`⌘K`), native Gmail/M365 OAuth2 + `lettre` MIME mail, pure-Rust `.xlsx` import/export, live SSE sync stream, OTA release gate, and embedded React 19 SPA.
- `ui/app/` — Embedded React 19 + TypeScript + Vite PWA (`EN`/`DE`/`HI`/`AR` RTL + Chalk/Obsidian themes + OpenUI Generative Studio + offline write guard).

## Modular Architecture (`1` Always-On Core + `30` Toggleable Modules)
- **Core Ledger & Trust Spine (Always On):** `core-ledger` — passkey WebAuthn + TOTP step-up, policy-enforced role access, `SKR03`/`SKR04`/`SKR42`/`Drittmittel` accounting, bank reconciliation, GoBD Document Vault, audit chain, and encrypted backups.
- **30 Toggleable Workspace Modules:** Per-entity activation via `statera module enable|disable|profile` or the in-app **App Store**, enforced server-side across REST, `/json/2/`, SSE, and MCP.
- **15 Organization Profiles & 50 Signed Extension Packs:** Isolated in `x_*` custom models and fuel-metered zero-import WASM (`cartridges/registry.toml`, `cartridges/removed.toml`, `cartridges/revoked.toml`).

## Formal Verification & Single-Source Specifications
- `specifications/*.toml` — 6 single-source declarative specifications compiled deterministically via `scripts/spec_synth.py --check` into both formal proof modules (`proof/generated/`) and Rust kernels (`crates/statera-core/src/verified_kernels/`).
- `proof/` — 55 verified proof modules, 527 machine-checked theorems, zero unproven axioms (`bash proof/check.sh`), plus a 594-vector live differential verification suite (including all 442 role×action×step-up combinations).

## Deployment, Static Site & Companion Bridges
- `Dockerfile` — Rootless multi-arch (`linux/amd64` + `linux/arm64`) `FROM scratch` container (`1000:1000`, static `age v1.4.0`, zero CVEs, published to `ghcr.io/hemangkumawat/statera:0.16.0`).
- `deploy/omarchy/` & `deploy/once/` — Native Linux installer, Podman Quadlet, and Compose manifests.
- `deploy/bridges/` — Optional loopback-only (`127.0.0.1`, HMAC-SHA256 authenticated) local bridges for German AqBanking/Hibiscus (`deploy/bridges/aqbanking_bridge.py`) and ELSTER ERiC (`deploy/bridges/eric_sidecar.py`).
- `website/` & `docs/` — Bilingual zero-bloat static landing site and German Steuerberater/Verein/University compliance pack deployed via `.github/workflows/deploy-docs.yml`.
