# Statera Architecture Map (`v0.12.0`)

## Workspace Crates (`#![forbid(unsafe_code)]`, all files <= 500 LOC)
- `crates/statera-core/` — Pure, IO-free business kernels (double-entry ledger, EN 16931 VAT conservation, FIFO/AVCO inventory, German tax & statutory rules, passkey auto-seal, RBAC policy, module graph, WASM capability verifier, workflow evaluator, and verified specs).
- Cryptography crate — Cryptographic primitives: TLS 1.3 transport, signed SHA3-256 append-only audit chain, release signature verification, TOTP/WebAuthn verification, and encrypted disaster-recovery archive helpers.
- `crates/statera-store/` — SQLite WAL persistence (plus optional PostgreSQL `SERIALIZABLE` backend), atomic transactions, DATEV EXTF v700, GoBD Z3 IDEA, ELSTER XML, XRechnung/ZUGFeRD, BSI TSE / DSFinV-K, GoBD Document Vault, and module/extension persistence.
- `crates/statera-cli/` — Unified server (`axum`), CLI (`clap`), `/json/2/` API, 82-tool + 8-resource MCP server (stdio + HTTP), live SSE sync stream, OTA release gate, and embedded React SPA.
- `ui/app/` — Adaptive React + TypeScript workspace (`EN`/`DE`/`HI`/`AR` + Chalk/Obsidian themes + offline write protection).
- `ui/rune/` — Native terminal/desktop cockpit.

## Formal Verification & Single-Source Specifications
- `specifications/*.toml` — Single-source declarative specs compiled deterministically into both formal proof modules (`proof/generated/`) and Rust kernels (`crates/statera-core/src/verified_kernels/`).
- `proof/` — 55 verified modules, 527 machine-checked theorems, zero unproven axioms (`bash proof/check.sh`), plus a 594-vector live differential verification suite (including all 442 role×action×step-up combinations).

## Deployment & Companion Bridges
- `Dockerfile` — Rootless multi-arch (`linux/amd64` + `linux/arm64`) `FROM scratch` container (`1000:1000`, zero CVEs).
- `deploy/omarchy/` — Native Linux installer, Podman Quadlet, and package metadata.
- `deploy/bridges/` — Optional loopback-only local bridges for German AqBanking/Hibiscus (`aqbanking_sidecar.py`) and ELSTER ERiC (`eric_sidecar.py`).
