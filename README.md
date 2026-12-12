# Statera

> **The formally verified, post-quantum Rust ERP, Growth CRM & AI Support Desk.**  
> Clean-room, Omarchy/DHH-style open-source (`MIT OR Apache-2.0`) successor unifying **Odoo 19/20 (Community + Enterprise parity)**, **GoHighLevel (CRM, Pipelines, Workflows & Snapshots)**, AND **Intercom/Zendesk (\$0/resolution AI Support Widget, SQLite FTS5 KB & Portal)** into one lightweight binary.

*Statera* (Latin: precision balance scale) is built on one physical principle: **a business is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory mass and FIFO valuation layers equal the GL stock account to the cent. Posted legal documents and hard lock dates never move backward. Half-open venue/asset reservations never double-book. Workflows never loop infinitely or violate EU DSGVO opt-outs. Cash drawers reconcile to the cent. Cryptographic transport, backups, and audit trails resist both classical and quantum adversaries from day one.

1. **Lean 4 Everywhere (Self-Proving System):** **286 kernel-checked Lean 4 theorems across 37 proof modules (`0 sorryAx`, `0 warnings`)** covering double-entry ledger, Progressive Passkey Auto-Seal (`PasskeyAndHospitality.lean`: Open-Kitchen Mode before first Master/Chef passkey → automatic monotonic Passkey-Only lock on enrollment), Ring-1 AI Support Desk safety (`SupportDeskSafety.lean`: untrusted-context prompt quarantine, 6-digit OTP gate for bookings/orders/private tickets, escalation monotonicity, Host-locked custom portal routing, deflection rate conservation), German tax filing (`UStVA`, `Bewirtung 70/30`, `GWG €800`, `Geschenke €50 Freigrenze`, `§ 19 UStG 2025/2026`, `GewSt`/`KSt`, 2-step ELSTER submit gate), German tax auditing (`Betriebsprüfung § 193 AO`, `Kassenminusprüfung`, `Lückenprüfung`, float-free Benford `N ≥ 30` gate, 2026 `§ 12 Abs. 2 Nr. 15 UStG` 7% food / 19% drinks, Z1 read-only `Betriebspruefer` scope), post-quantum profile enforcement & inductive audit-chain history uniqueness, inventory, AVCO/FIFO valuation `SUM(layers) == GL`, HGB § 290/§ 311 consolidation control gate (29% associate exclusion), `Ist` cash-basis VAT conservation, FX revaluation & CTA balance, ArbZG/MiLoG working-time & cross-entity parameterized Minijob caps, BEG IV retention vs DSGVO Art. 17 crypto-shredding, FinTS/EBICS `BOOK`-only idempotency, multi-tenant agency snapshot isolation, WASM capability confinement, monotonic 5-tier lock dates, local unreconcile, straight-line/declining depreciation, subscriptions & collection locks, half-open venue/asset reservations, POS + German BSI TSE, GoHighLevel DSGVO consent/DND + budgeted workflows + portable snapshots, First-Party Attribution Vault + DSGVO-gated `ML-DSA-65` Meta CAPI/Google Offline Conversions + 6-channel inbox DND + Posted-Cash ROAS, Open Banking + Cedar RBAC + WebAuthn Passkey anti-replay, Hospitality 19%/7% VAT + Gift Vouchers + GoBD Vault, AgentGate safety, Pons clean-room license firewall, and `/json/2/` bearer scoping — continuously cross-checked against the compiled Rust binary via a live **direct-import Lean 4 differential oracle** (`proof/Oracle.lean`).
2. **Pure Rust, Single-Binary Simplicity (DHH / Omarchy / Stark Varg / ONCE / My Own Data Center):** `#![forbid(unsafe_code)]`, zero clippy warnings under BeautifulRust strict pedantic lints, single stripped release binary (`~20 MiB` Core / `~24 MiB` Enterprise `--features wasm,postgres`, `< 17 MiB` idle RSS, `~2 ms` `/up`), SQLite WAL + `FTS5` (optional PostgreSQL 16+ `SERIALIZABLE`), **Stark Varg Dual-Mode Browser UI** with trilingual/RTL i18n (`EN`/`DE`/`HI`/`AR`) & server-persisted `ink.js` overlay, built-in **GoBD Document Vault**, pure-Rust **0%-fee SEPA GiroCode QR SVGs**, `<1 KB` `/t.js` tracking & 1-line iframe-isolated `/w.js` AI Support Widget + Host-locked `/support` Customer Portal, reproducible rootless multi-stage `Dockerfile`, full **Odoo 19/20 `/json/2/` CRUD + Domain + `read_group`**, **21-tool stdio MCP server**, Omarchy BBS door (`statera door`), **6 `ML-DSA-65`-signed starter cartridges** (`cartridges/`), and native GPU desktop/POS cockpit (`ui/rune/` via `anomalyco/rune`).
3. **Post-Quantum Native (IWinter Security Baseline):** Mandatory hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), real NIST FIPS 204 `ML-DSA-65` (`fips204`) signed SHA3-256 append-only GoBD audit chains, Edge POS sync batches, agency vertical snapshots & starter cartridges, and `age1pq1` (`ML-KEM-768 + X25519`) encrypted backups with automated `--verify-restore`.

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

### Verified Code, Proofs, Cartridges, UI & Packaging
- `proof/` — **286 kernel-checked Lean 4 theorems across 37 modules (`36` spec modules + direct-import `Oracle.lean`, `0 sorryAx`, `0 warnings`) + live differential oracle**: run `bash proof/check.sh`.
- `cartridges/` — **6 `ML-DSA-65`-signed starter cartridges** (`hospitality-de`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`), **14 swappable German bank mini-modules** (`cartridges/banks/`, Sparkasse, Commerzbank + 12 with IBAN Mod-97 auto-detect & GitHub sync), and **15 swappable BYO-AI & external service mini-modules** (`cartridges/services/`, Claude/Gemini/Codex CLIs, local Ollama, BYO API keys, Stripe, Mollie, Fiskaly/Swissbit TSE, SMTP/IMAP, OpenWA, Sipgate, CalDAV).
- `AGENTS.md` & `.statera/notes/` — **DHH × Omarchy Agent Operations Pack** (`01-architecture-rings` through `05-agent-safety-envelope`), live **`statera doctor`** ground-truth self-diagnosis, and in-app **Owner ↔ Agent Mini-Notes Queue**.
- `docs/ARCHITECTURE-DHH-OMARCHY-MODULARITY.md` — Ring-0 core ledger, 10 Ring-1 toggleable modules (including `support-desk`) with DAG dependency guard, 7 one-click industry profiles, and Ring-2 install/remove cartridges.
- `docs/MIGRATION-GUIDE-ODOO-AND-GHL.md` — Scoped Odoo 19/20 (`core-books`, `valuation`, `diff-odoo`) and GoHighLevel migration & ledger-safe rollback guide.
- `crates/` — `#![forbid(unsafe_code)]` Rust workspace (`statera-core`, `statera-pqc`, `statera-store`, `statera-cli`), all files `≤ 500 LOC`, `0` clippy warnings (`-D warnings`).
- `ui/rune/` — Standalone native GPU desktop & POS cockpit (`statera-ui`, `#![forbid(unsafe_code)]`) built on `anomalyco/rune` with live Omarchy `colors.toml` theming.
- `Dockerfile`, `hooks/{pre-backup,post-restore}`, `deploy/modc/statera/`, `deploy/once/compose.yml`, `deploy/omarchy/{statera.pkg.toml,install.sh}` — Reproducible rootless multi-stage container + MODC, Omarchy Server & ONCE packaging.

## Quick Start

### 3-Second Hospitality Demo (Open-Kitchen Mode → Auto-Seals on First Master/Chef Passkey)
```bash
statera demo --port 8080
```
See [MEMO.md](MEMO.md) (v1.0 `hospitality-de` wedge) and [eval/hospitality_behavior_eval.md](eval/hospitality_behavior_eval.md).

### Option A: Single Container (`Podman` / `Docker` / `My Own Data Center` / `ONCE`)
```bash
# Multi-arch (linux/amd64 + linux/arm64), ~61 MB Alpine 3.25 image, non-root 1000:1000, age v1.4.0 (age1pq1), 0 CVEs
podman run -d --name statera \
  -p 8432:8080 \
  -v statera-data:/storage \
  -e STATERA_COMPANY="My Company GmbH" \
  -e STATERA_COUNTRY="DE" \
  ghcr.io/hemangkumawat/statera:0.4.0
# Open http://localhost:8432  (Stark Varg Obsidian & Chalk · Simple Owner Mode + Pro/Engineer Mode)
```
On **My Own Data Center (Omarchy Server)**: open **App Store › Stores**, enable **Modc** (or **Add by link** to the Statera PR), and install **Statera** with one click.

### Option B: Omarchy / Linux Native Install (`deploy/omarchy/install.sh`)

```bash
# Inspectable 1-command local install (builds or copies binary, sets up systemd --user service, runs statera doctor)
bash deploy/omarchy/install.sh
```

### Option C: Run Directly From Source / Binary

```bash
# 1. Verify all 286 Lean 4 theorems across 37 modules (0 sorryAx, 0 warnings)
bash proof/check.sh

# 2. Seed a rich multi-venue demo OR initialize a clean company & open the Guided Setup Wizard in browser
statera --db ./company.db seed-demo
statera --db ./company.db serve --host 127.0.0.1 --port 8432 --fiscal-mode dev_sandbox

# 3. Modularity, Ground-Truth Diagnosis, POS KassenSichV & GoBD Operations
statera --db ./company.db doctor                                             # Live health, host CLIs & open Agent Mini-Notes
statera --db ./company.db module list                                        # Inspect Ring 0/1/2 modules & cartridges
statera --db ./company.db module profile hospitality-de                      # Switch vertical profile cleanly
statera --db ./company.db verify --json --lean-oracle proof/Oracle.lean      # 103/103 Rust <-> Lean 4 oracle match
statera --db ./company.db mcp                                                # 21 stdio MCP tools
statera --db ./company.db door                                               # Omarchy Server BBS door
```
