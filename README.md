# Statera

> **The formally verified, post-quantum, AI-native Rust ERP, Growth CRM, Hospitality OS & AI Support Desk.**  
> Clean-room, DHH × Omarchy open-source (`MIT OR Apache-2.0`) single binary unifying **Odoo 19/20 (Community + Enterprise parity)**, **GoHighLevel (CRM, Pipelines, Workflows & Snapshots)**, **Zenchef + Delivery Aggregators + StarLight Banquet**, AND **Intercom/Zendesk (\$0/resolution AI Support Widget, SQLite FTS5 KB & Portal)** — modularized for Restaurants, NGOs (`SKR42`), Universities (`Drittmittel`), Agencies, Trades, Manufacturing & Holding Groups.

*Statera* (Latin: precision balance scale) is built on one physical principle: **a business is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory mass and FIFO valuation layers equal the GL stock account to the cent. Posted legal documents and hard lock dates never move backward. Half-open venue/asset reservations never double-book. Workflows never loop infinitely or violate EU DSGVO opt-outs. Cash drawers reconcile to the cent. Cryptographic transport, backups, and audit trails resist both classical and quantum adversaries from day one.

1. **Lean 4 Everywhere + Lanyon-Style Spec-to-Proof+Rust Synthesis:** **357 kernel-checked Lean 4 theorems across 46 proof modules (`39` core + `6` Lanyon-style synthesized kernels in `specifications/*.toml` → `proof/generated/*.lean` + `crates/statera-core/src/verified_kernels/*.rs` + direct-import `Oracle.lean`, `0 sorryAx`, `0 warnings`, `0` spec↔Rust drift enforced in CI)** covering double-entry ledger, EN 16931 VAT conservation, Progressive Passkey Auto-Seal (`PasskeyAndHospitality.lean`), Temp Staff Auto-Expiring Leases & Break-Glass Diagnostics (`StaffAccessAndDiagnostics.lean`), IWinter PQC OTA Safety & A/B Rollback (`OtaUpdateSafety.lean`), AI Support Desk prompt quarantine & OTP gating, German tax filing & `Betriebsprüfung § 193 AO` auditing (`UStVA`, `Bewirtung 70/30`, `GWG`, `§ 19 UStG`, `Kassenminusprüfung`, `Lückenprüfung`, Benford, Z1 read-only `Betriebspruefer`), HGB § 290/§ 311 consolidation control gate (29% minority associate exclusion), `Ist` cash-basis VAT, FX revaluation & CTA, AVCO/FIFO == GL stock, ArbZG/MiLoG & cross-entity Minijob caps, BEG IV retention vs DSGVO crypto-shredding, FinTS/EBICS/AqBanking idempotency, Calm Mail non-destructive screener, Delivery Aggregators, Omarchy declarative `*.toml` workflows, WASM capability confinement, subscriptions/rentals, half-open venue/asset overlap, POS + German BSI TSE, GoHighLevel consent/DND + attribution + CAPI + Posted-Cash ROAS, and `AgentGate` ceilings — continuously cross-checked via a live **103-vector direct-import Lean 4 differential oracle** (`proof/Oracle.lean`).
2. **DHH × Omarchy Three-Ring Modularity & 50 Uploadable Cartridges:** Single stripped release binary (`31 MB` Core, `#![forbid(unsafe_code)]`, `0` pedantic Clippy warnings, every source file `≤ 500 LOC`, `0` Trivy CVEs), SQLite WAL + `FTS5` (optional PostgreSQL 16+ `SERIALIZABLE`), **Stark Varg Adaptive Browser & PWA UI** (`EN`/`DE`/`HI`/`AR` RTL + `ink.js` + ultrawide auto-snapping Bento & reorganisable cards + adaptive thin-slice Most-Used top bar + Fail-Closed Write Lock + opt-in RAM Floating Mic Blackbox), **25 Ring-0/1 toggleable modules** (incl. `science-lab-ops`, `reputation-reach`, `postiz-social-autopilot`, `venue-edge-ops`, and 6 NGO/SevaHub/Krishi modules), **14 one-click organization profiles** (`hospitality-de`, `ghost-kitchen-de`, `fine-dining-de`, `ngo-verein-de` + `SKR42`, `ngo-international`, `seva-hub-aol-de`, `university-lab-de` + `Drittmittel`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`, `community-custom`, `minimal-books`), **1-click `ML-DSA-65`-signed Steuerberater Sign-Off Pack (`.zip`) + live SKR03/SKR04/SKR42/Drittmittel switcher**, **50 `ML-DSA-65`-signed cartridges** (`8` verticals + `20` Odoo/StarLight/GoHighLevel/Zenchef extra packs + `7` SevaHub / Art of Living packs + `7` Krishi Deck / Agency packs + `8` Science & Campus packs), **15 German bank drivers** (incl. Ring-3 `AqBanking`/`Hibiscus`), and **15 BYO-AI & service connectors**.
3. **DHH × Omarchy AI-Native Control Plane:** Embedded runtime skills (`skills/statera/` + `statera-make-cartridge` + `statera-make-workflow`) linked into Claude Code, Antigravity, Codex, Cursor, OpenCode & Pi via `statera agent skills-link`, self-describing `statera commands --json`, public `GET /llms.txt`, live company-filtered `GET /api/v1/agent/manifest.json`, **38-tool + 4-resource MCP server** running over BOTH local stdio (`statera mcp`) and remote HTTP (`POST /api/v3/mcp`), 22-model Odoo 19/20 `/json/2/` CRUD + `read_group`, `statera agent make`, headless `statera agent look`, and 1-click **Agent Handoff Packet** in the UI.
4. **Post-Quantum Native (IWinter Security Baseline):** Mandatory hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), real NIST FIPS 204 `ML-DSA-65` (`fips204`) signed SHA3-256 GoBD audit chains, Steuerberater packs, Edge POS sync, snapshots & cartridges, and `age1pq1` (`ML-KEM-768 + X25519`) encrypted backups with automated `--verify-restore`.

---

## Layout

### Specifications, Proofs, Cartridges, Skills, Code & Packaging
- `specifications/` & `scripts/lanyon_synth.py` — **Lanyon-style single-source specifications** (`*.toml`) compiled deterministically into both `proof/generated/*.lean` and `crates/statera-core/src/verified_kernels/*.rs` (drift fails `proof/check.sh` and CI).
- `proof/` — **357 kernel-checked Lean 4 theorems across 46 modules (`39` core + `6` generated + `Oracle.lean`, `0 sorryAx`, `0 warnings`)**: run `bash proof/check.sh`.
- `skills/` — **Embedded Omarchy-style runtime agent skills** (`skills/statera/SKILL.md` + 5 topic guides + `statera-make-cartridge` + `statera-make-workflow`) linked across harnesses via `statera agent skills-link` and served over MCP `statera://skills/statera`.
- `AGENTS.md` & `.statera/notes/` — **Contributor Agent Operations Pack**, live `statera doctor`, and Owner ↔ Agent Mini-Notes queue.
- `cartridges/` — **50 `ML-DSA-65`-signed cartridges** (`cartridges/registry.toml`: `8` verticals + `20` Odoo/StarLight/GoHighLevel/Zenchef extras + `14` SevaHub/AoL & Krishi Deck packs + `8` Science/Campus packs), **15 German bank drivers** (`cartridges/banks/`), **15 BYO-AI & service connectors** (`cartridges/services/`), and **Omarchy `*.toml` workflows** (`cartridges/workflows/`).
- `crates/` — `#![forbid(unsafe_code)]` Rust workspace (`statera-core`, `statera-pqc`, `statera-store`, `statera-cli`), every `.rs/.ts/.tsx/.css` file `≤ 500 LOC`, `0` pedantic Clippy warnings.
- `ui/app/` & `ui/rune/` — Embedded Stark Varg React SPA + standalone native GPU desktop/POS cockpit (`anomalyco/rune`).
- `Dockerfile`, `hooks/{pre-backup,post-restore}`, `deploy/modc/statera/`, `deploy/once/compose.yml`, `deploy/omarchy/{statera.pkg.toml,install.sh}`, `deploy/bridges/aqbanking_bridge.py` — Reproducible rootless multi-arch container, MODC, Omarchy Server, ONCE & German AqBanking packaging.

### Clean-Room Odoo 19/20 & GoHighLevel Reverse Engineering (`docs/`)
- [docs/re/01-accounting-fiscal-banksync.md](docs/re/01-accounting-fiscal-banksync.md) through [docs/re/11-odoo19-enterprise-real-xray-and-v2-app-architecture.md](docs/re/11-odoo19-enterprise-real-xray-and-v2-app-architecture.md) — Clean-room Odoo 19/20 & GoHighLevel (`667` API operations, `68` triggers, `87` actions) architectural X-rays.
- [docs/STATERA-DOCTRINE.md](docs/STATERA-DOCTRINE.md) · [docs/ARCHITECTURE-DHH-OMARCHY-MODULARITY.md](docs/ARCHITECTURE-DHH-OMARCHY-MODULARITY.md) · [docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md](docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md) · [docs/MIGRATION-GUIDE-ODOO-AND-GHL.md](docs/MIGRATION-GUIDE-ODOO-AND-GHL.md).

---

## Quick Start

### 3-Second Hospitality Demo (Open-Kitchen Mode → Auto-Seals on First Master/Chef Passkey)
```bash
statera demo --port 8080
```
See [MEMO.md](MEMO.md) (v1.0 `hospitality-de` wedge) and [eval/hospitality_behavior_eval.md](eval/hospitality_behavior_eval.md).

### Option A: Single Multi-Arch Container (`Podman` / `Docker` / `My Own Data Center` / `ONCE`)
```bash
# Multi-arch (linux/amd64 + linux/arm64), ~61 MB Alpine 3.25 image, non-root 1000:1000, age1pq1, 0 CVEs
podman run -d --name statera \
  -p 8432:8080 \
  -v statera-data:/storage \
  -e STATERA_COMPANY="My Company GmbH" \
  -e STATERA_COUNTRY="DE" \
  -e STATERA_WEBHOOK_SECRET="$(openssl rand -hex 32)" \
  ghcr.io/hemangkumawat/statera:0.8.2
# Open http://localhost:8432  (Stark Varg Obsidian & Chalk · Simple Owner Mode + Pro/Engineer Mode)
```
On **My Own Data Center (Omarchy Server)**: open **App Store › Stores**, enable **Modc**, and install **Statera** with one click.

### Option B: Omarchy / Linux Native Install (`deploy/omarchy/install.sh`)
```bash
bash deploy/omarchy/install.sh
```

### Option C: CLI, Modularity, Proofs & AI-Native Control Plane
```bash
# 1. Verify all 357 Lean 4 theorems (46 modules, 6 Lanyon specs, 0 drift, 0 sorryAx)
bash proof/check.sh

# 2. Seed a demo or initialize a clean company & start the server
statera --db ./company.db seed-demo
statera --db ./company.db serve --host 127.0.0.1 --port 8432 --fiscal-mode dev_sandbox

# 3. AI-Native Agent Setup (Claude Code, Antigravity, Codex, Cursor, OpenCode, Pi)
statera agent skills-link                                           # Link embedded runtime skills across harnesses
statera agent mcp-config --url http://127.0.0.1:8432                # Print stdio + remote HTTP MCP config
statera commands --json                                             # Self-describing CLI command table
statera --db ./company.db agent manifest                            # Live company routes, models & x_* schemas
statera --db ./company.db doctor                                    # Live ground-truth sensor & open agent notes
statera --db ./company.db mcp                                       # 38 tools + 4 resources stdio MCP server

# 4. Universal Modularity, 50 Signed Cartridges & Formal Verification
statera --db ./company.db module profile seva-hub-aol-de            # Switch org profile (Hospitality/NGO/SevaHub/Uni/Agency/...)
statera cartridges registry --query seva                            # Browse 50 signed packs (SevaHub, Krishi, Odoo, StarLight, GHL)
statera --db ./company.db module upload cartridges/extra-starlight-hotel-pms/manifest.toml
statera --db ./company.db verify --json --lean-oracle proof/Oracle.lean
```
