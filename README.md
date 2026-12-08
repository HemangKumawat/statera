# Statera

> **The formally verified, post-quantum Rust ERP & Growth CRM.**  
> Clean-room, Omarchy/DHH-style open-source (`MIT OR Apache-2.0`) successor unifying **Odoo 19/20 (Community + Enterprise parity)** AND **GoHighLevel (CRM, Pipelines, Workflows & Snapshots)** into one lightweight binary.

*Statera* (Latin: precision balance scale) is built on one physical principle: **a business is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory mass and FIFO valuation layers equal the GL stock account to the cent. Posted legal documents and hard lock dates never move backward. Half-open venue/asset reservations never double-book. Workflows never loop infinitely or violate EU DSGVO opt-outs. Cash drawers reconcile to the cent. Cryptographic transport, backups, and audit trails resist both classical and quantum adversaries from day one.

1. **Lean 4 Everywhere (Self-Proving System):** **150 kernel-checked Lean 4 theorems across 19 proof modules (`0 sorryAx`, `0 warnings`)** covering double-entry ledger, inventory, FIFO valuation `SUM(layers) == GL`, monotonic 5-tier lock dates, local unreconcile, straight-line depreciation, subscriptions & collection locks, half-open venue/asset reservations, POS + German BSI TSE, GoHighLevel DSGVO consent/DND + budgeted workflows + portable snapshots, First-Party Attribution Vault + DSGVO-gated `ML-DSA-65` Meta CAPI/Google Offline Conversions + 6-channel inbox DND + Posted-Cash ROAS (`AttributionAndCapi.lean`), Open Banking `camt.053` idempotency + `pain.001` Passkey dual-control + `SEPA GiroCode` + Cedar-compatible RBAC/ABAC policy (`Forbid` overrides `Permit`) + monotonic `WebAuthn` Passkey anti-replay (`BankingAndSecurity.lean`), Hospitality 19%/7% VAT + Gift Voucher `SKR03 1718` deferred-liability conservation + Auto-Sorting/Auto-Renaming `GoBD` Document Vault immutability & path safety (`HospitalityAndDocs.lean`), AgentGate safety (`agent_cannot_self_escalate`), WASM extension isolation, Pons clean-room license firewall, and `/json/2/` read-only bearer scoping — continuously cross-checked against the compiled Rust binary via a live **30-case Lean 4 differential oracle** (`proof/Oracle.lean`).
2. **Pure Rust, Single-Binary Simplicity (DHH / Omarchy / Stark Varg / ONCE / My Own Data Center):** `#![forbid(unsafe_code)]`, zero clippy warnings under BeautifulRust strict pedantic lints, single static release binary (`dist/statera`), SQLite WAL + `FTS5` full-text search, **Stark Varg Dual-Mode Browser UI** (`STARK OBSIDIAN` + sunlit `STARK CHALK` AAA contrast · Simple Owner Mode + Pro/Engineer Mode), built-in **server-native Auto-Sorting & Auto-Renaming `GoBD` Document Vault** (works 100% standalone on CPU-only servers with optional local RTX GPU Ollama hook), pure-Rust **0%-fee SEPA GiroCode QR SVGs** on every order, `<1 KB` `/t.js` tracking snippet, reproducible rootless multi-stage `Dockerfile`, native **Odoo 19/20 `POST /json/2/<model>/<method>`** API, **21-tool stdio MCP server**, Omarchy BBS door (`statera door`), and native GPU desktop/POS cockpit (`ui/rune/` via `anomalyco/rune`).
3. **Post-Quantum Native (IWinter Security Baseline):** Mandatory hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), real NIST FIPS 204 `ML-DSA-65` (`fips204`) signed SHA3-256 append-only GoBD audit chains & conversion outbox envelopes, `age1pq1` (`ML-KEM-768 + X25519`) encrypted backups, and `0` Trivy CVEs across all severities (`LOW`–`CRITICAL`) on both `Cargo.lock` and `ui/rune/Cargo.lock`.

---

## Layout

### Clean-Room Odoo 19/20 & GoHighLevel Reverse Engineering (`docs/`)
- [docs/re/01-accounting-fiscal-banksync.md](docs/re/01-accounting-fiscal-banksync.md) — Odoo 19/20 Enterprise Accounting, 5-tier lock dates, bank reconciliation graph, fixed assets/deferrals, German fiscal compliance, and failure modes F1–F10.
- [docs/re/02-mrp-wms-valuation-quality.md](docs/re/02-mrp-wms-valuation-quality.md) — Odoo 19/20 Enterprise Valuation (Standard/AVCO/FIFO + landed costs), WMS/GS1-128/FEFO, MRP BoMs/by-products/subcontracting/PLM, Quality/Maintenance.
- [docs/re/03-studio-subs-payroll-ai.md](docs/re/03-studio-subs-payroll-ai.md) — Odoo 19/20 Studio typed replacement, Subscriptions/proration/collection locks, German Payroll legal boundary (DATEV LODAS), Helpdesk/Rental, and Odoo 20 AI/MCP vs Statera `AgentGate`.
- [docs/re/04-pons-orm-views-transpiler.md](docs/re/04-pons-orm-views-transpiler.md) — Ground-truth 18→19→20 ORM delta, `/json/2/` protocol, empirical 655-addon Tier 1/2/3 census, and `statera pons inspect` spec.
- [docs/re/05-gohighlevel-crm-workflows-snapshots.md](docs/re/05-gohighlevel-crm-workflows-snapshots.md) — Clean-room GoHighLevel CRM, DSGVO consent/DND, workflows, calendars, snapshots, and 10 failure modes mapped to Lean 4.
- [docs/re/06-gohighlevel-complete-system-map-and-dhh-rethink.md](docs/re/06-gohighlevel-complete-system-map-and-dhh-rethink.md) — Complete 42-module / 627-endpoint / 59-webhook `CC0-1.0` GoHighLevel OpenAPI X-ray, live 36-tool `ghl-mcp v1.0.0` audit, and DHH/Omarchy subtraction matrix ([docs/ghl-openapi-graph.json](docs/ghl-openapi-graph.json)).
- [docs/re/07-ghl-complete-42-module-tracking-meta-google-social-ai-map.md](docs/re/07-ghl-complete-42-module-tracking-meta-google-social-ai-map.md) — All 42 modules, Facebook/Instagram/Google/Tracking/CAPI/Social/AI architecture, and audited permissive GitHub MCP/OSS repo registry.
- [docs/re/08-ghl-exhaustive-function-by-function-scrub.md](docs/re/08-ghl-exhaustive-function-by-function-scrub.md) — Exhaustive function-by-function scrub of all `667` official API operations (`627` v3 + `40` v2-only), `59` webhooks, `16` UI surface groups, `68` workflow triggers, and `87` workflow actions ([docs/ghl-complete-function-catalog.json](docs/ghl-complete-function-catalog.json)).
- [docs/re/09-open-banking-security-and-stark-varg-design.md](docs/re/09-open-banking-security-and-stark-varg-design.md) — Open Banking (FinTS 3.0, EBICS 3.0, PSD2/XS2A, ISO 20022, SEPA GiroCode, BSI TSE / DSFinV-K 3.0, DATEV, ELSTER), Open Security (`cedar-policy` Rust+Lean 4, `webauthn-rs`, PQC, SQLCipher, CrowdSec, Cosign), and the **Stark Varg** dual-mode UX system.
- [docs/re/10-ghl-live-frontend-backend-xray-and-unified-statera-master-blueprint.md](docs/re/10-ghl-live-frontend-backend-xray-and-unified-statera-master-blueprint.md) — Live authenticated GoHighLevel X-Ray (`141` micro-frontends, `1,063` Vue routes, `88` Vuex + `18` Pinia stores, `175` live internal backend APIs across `43` services) + Unified Statera Master Build Roadmap ([docs/ghl-live-architecture-xray.json](docs/ghl-live-architecture-xray.json)).
- [docs/STATERA-DOCTRINE.md](docs/STATERA-DOCTRINE.md) · [docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md](docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md) · [docs/OMARCHY-AND-PLUGIN-ROADMAP.md](docs/OMARCHY-AND-PLUGIN-ROADMAP.md) · [docs/ARCHITECTURE-MAP.md](docs/ARCHITECTURE-MAP.md).

### Verified Code, Proofs, UI & Packaging
- `proof/` — **150 kernel-checked Lean 4 theorems across 19 modules (`0 sorryAx`, `0 warnings`) + 30-case executable differential oracle**:
  - [Ledger.lean](proof/Ledger.lean) (8) · [Inventory.lean](proof/Inventory.lean) (6) · [SecurityPqc.lean](proof/SecurityPqc.lean) (8) · [AgentGate.lean](proof/AgentGate.lean) (6) · [ExtensionSafety.lean](proof/ExtensionSafety.lean) (6) · [BridgeSafety.lean](proof/BridgeSafety.lean) (6) · [Idempotency.lean](proof/Idempotency.lean) (6) · [ApprovalAndUstva.lean](proof/ApprovalAndUstva.lean) (6) · [Commerce.lean](proof/Commerce.lean) (6) · [PosTse.lean](proof/PosTse.lean) (6) · [ReconcileAndLocks.lean](proof/ReconcileAndLocks.lean) (10) · [ValuationAndMrp.lean](proof/ValuationAndMrp.lean) (10) · [SubscriptionsAndRental.lean](proof/SubscriptionsAndRental.lean) (10) · [PonsStaticSafety.lean](proof/PonsStaticSafety.lean) (6) · [GrowthAndWorkflows.lean](proof/GrowthAndWorkflows.lean) (14) · [AttributionAndCapi.lean](proof/AttributionAndCapi.lean) (12) · [BankingAndSecurity.lean](proof/BankingAndSecurity.lean) (12) · [HospitalityAndDocs.lean](proof/HospitalityAndDocs.lean) (12) · [Oracle.lean](proof/Oracle.lean) · [check.sh](proof/check.sh).
- `crates/` — `#![forbid(unsafe_code)]` Rust workspace (`statera-core`, `statera-pqc`, `statera-store`, `statera-cli`), full unit test suite passing, `0` clippy warnings, `0` Trivy CVEs (`LOW`–`CRITICAL`).
- `ui/rune/` — Standalone native GPU desktop & POS cockpit (`statera-ui`, `#![forbid(unsafe_code)]`, `0` clippy warnings, `0` Trivy CVEs) built on `anomalyco/rune` with live Omarchy `colors.toml` theming.
- `Dockerfile`, `assets/icon.svg`, `hooks/{pre-backup,post-restore}`, `deploy/modc/statera/` — Reproducible rootless multi-stage container + My Own Data Center & `basecamp/once` packaging.

## Quick Start

### Option A: Single Container (`Podman` / `Docker` / `My Own Data Center` / `ONCE`)
```bash
# Multi-arch (linux/amd64 + linux/arm64), ~61 MB Alpine 3.25 image, non-root 1000:1000, age v1.4.0 (age1pq1), 0 CVEs
podman run -d --name statera \
  -p 8432:8080 \
  -v statera-data:/storage \
  -e STATERA_COMPANY="My Company GmbH" \
  -e STATERA_COUNTRY="DE" \
  ghcr.io/hemangkumawat/statera:0.1.0
# Open http://localhost:8432  (Stark Varg Obsidian & Chalk · Simple Owner Mode + Pro/Engineer Mode)
```
On **My Own Data Center (Omarchy Server)**: open **App Store › Stores**, enable **Modc** (or **Add by link** to the Statera PR), and install **Statera** with one click.

### Option B: Native Binary (`dist/statera`)

```bash
# 1. Verify all 150 Lean 4 theorems (0 sorryAx, 0 warnings)
bash proof/check.sh

# 2. Initialize & start the Stark Varg Dual-Mode Web Cockpit + /json/2/ API + /t.js
./dist/statera --db ./company.db init --name "My GmbH" --country DE --preset hospitality
./dist/statera --db ./company.db serve --port 8080

# 3. Auto-Sort & Auto-Rename a messy document inbox (100% standalone CPU or optional --ollama-url)
./dist/statera --db ./company.db doc scan-dir --inbox-dir ./inbox --vault-dir ./vault
./dist/statera --db ./company.db doc search --query "Rechnung"

# 4. Growth CRM, Banking (CAMT.053 / SEPA GiroCode QR / DATEV), POS/TSE & Self-Proof
./dist/statera --db ./company.db verify --json --lean-oracle proof/Oracle.lean   # 30/30 Rust <-> Lean 4 oracle match
./dist/statera --db ./company.db mcp                                             # 21 stdio MCP tools
./dist/statera --db ./company.db door                                            # Omarchy Server BBS door
```
