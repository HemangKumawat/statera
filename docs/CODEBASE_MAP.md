# Statera (`v0.17.0`) — Codebase & Modules Map

> Verified against the Statera `v0.17.0` workspace (`HemangKumawat/statera`). Every Rust, TypeScript, CSS, and check-script file stays `<= 500` LOC (enforced in CI).

## 1. Workspace Overview

| Layer | Path | Files | Total LOC | Purpose |
|---|---|---:|---:|---|
| `statera-core` | `crates/statera-core/src/` | 73 | 21,267 | Pure domain math, role access policy, German tax/VAT/hospitality rules, module catalog, spec-synthesized verified kernels, zero I/O |
| Cryptography Crate | `crates/` crypto library | 7 | 2,331 | Modern cryptography: FIPS 204 signatures, hybrid vault sealing, mandatory TLS 1.3 transport, WebAuthn/Argon2id/TOTP, `0600` secret I/O |
| `statera-store` | `crates/statera-store/src/` | 224 | 74,096 | SQLite WAL ledger + PostgreSQL 16 `SERIALIZABLE` parity, GoBD triggers, EN 16931/XRechnung/ZUGFeRD/PEPPOL/38-col DATEV DUO/ELSTER/DSFinV-K/TSE, 3-stage Mahnung, branding, all domain stores |
| `statera-cli` | `crates/statera-cli/src/` | 146 | 52,265 | Single-binary Axum HTTP/SSE server, MCP JSON-RPC (82 tools + 8 resources), CLI subcommands, Tantivy search, Gmail/M365 OAuth2 + MIME, native `.xlsx`, TLS egress/SSRF guard |
| Integration Tests | `crates/statera-cli/tests/` | 45 | 14,412 | End-to-end HTTP, MCP, fiscal, crypto, E-Rechnung, Mahnung, `.xlsx`, OAuth2, DR, and regression suites |
| React 19 + Vite UI | `ui/app/src/` | 176 | 49,758 | Embedded SPA (EN/DE/HI/AR RTL, Chalk/Obsidian themes, OpenUI Studio, Setup Wizard, passkey-only, zero-slop verified) |
| Formal Proofs | `proof/` | 60 | 10,415 | 55 proof modules, 527 machine-checked theorems, 0 unproven axioms (`bash proof/check.sh`) |
| Single-Source Specs | `specifications/` | 6 specs | 591 | Declarative `*.toml` kernels synthesized deterministically into `proof/generated/` and `crates/statera-core/src/verified_kernels/` |
| Extension Store & Workflows | `cartridges/` + `templates/` | 50 packs · 15 banks · 16 services · 15 workflows | — | Signed installable packs (`x_*`), kill-switch (`revoked.toml`), archive (`removed.toml`), starter template, declarative workflows |

---

## 2. Modular Architecture (`1` Always-On Core + `30` Toggleable Modules)

### Official Workspace Modules (`crates/statera-core/src/modules/mod.rs`)

Statera ships **31 catalog entries**: **1 always-on Core Spine** (`core-ledger`) plus **30 toggleable workspace modules** (only `inbox-crm` is enabled by default alongside `core-ledger`; all remaining 29 modules start off until enabled or activated by a profile).

| Module ID | Display Name | Layer | Category | Default |
|---|---|---|---|---|
| `core-ledger` | Core Ledger, Auth & GoBD Vault | Always-On Core Spine | `Core Spine` | `true` |
| `inbox-crm` | Omnichannel Inbox, Deals & E-Sign | Toggleable Module (1/30) | `Sales & Comms` | `true` |
| `support-desk` | AI Support Desk, Widget & Portal | Toggleable Module (2/30) | `Sales & Comms` | `false` |
| `meeting-crm` | Meeting Intelligence & Promise CRM | Toggleable Module (3/30) | `Sales & Comms` | `false` |
| `growth-automation` | Growth Workflows, Campaigns & AI KB | Toggleable Module (4/30) | `Marketing & Agency` | `false` |
| `hospitality-pos` | Restaurant POS, Floor Plan & KDS | Toggleable Module (5/30) | `Hospitality & Retail` | `false` |
| `reservations-host` | Table Reservations & Host Desk | Toggleable Module (6/30) | `Hospitality & Retail` | `false` |
| `delivery-aggregators` | Delivery Apps (Lieferando · Wolt · Uber · Direct €0) | Toggleable Module (7/30) | `Hospitality & Retail` | `false` |
| `omarchy-workflows` | Custom Workflows & Automation Recipes (`*.toml`) | Toggleable Module (8/30) | `Extensibility & Automation` | `false` |
| `voice-blackbox` | Voice Feedback & RAM Diagnostic Recorder (60s + ±1h) | Toggleable Module (9/30) | `Extensibility & Automation` | `false` |
| `reputation-reach` | Sentiment Radar & Consolidated Web Presence Reach | Toggleable Module (10/30) | `Marketing & Agency` | `false` |
| `social-autopilot` | Social Autopilot & Comment Sentiment Sync | Toggleable Module (11/30) | `Marketing & Agency` | `false` |
| `venue-edge-ops` | Edge Ops: CCTV, Wi-Fi, Remote Desk & IP-KVM | Toggleable Module (12/30) | `Infrastructure & Edge Ops` | `false` |
| `science-lab-ops` | Science & University Research Lab OS (ELN · LIMS · FAIR) | Toggleable Module (13/30) | `Science & Research Labs` | `false` |
| `banquet-events` | Banquet Halls, Signage & 0%-Fee Tickets | Toggleable Module (14/30) | `Hospitality & Events` | `false` |
| `inventory-mrp` | Inventory, FIFO/AVCO & Recipes | Toggleable Module (15/30) | `Supply & Production` | `false` |
| `projects-field` | Projects, Field Service & Helpdesk SLA | Toggleable Module (16/30) | `Delivery & Trades` | `false` |
| `team-hr-de` | Team Shifts, ArbZG Timeclock & LODAS | Toggleable Module (17/30) | `HR & German Payroll` | `false` |
| `compliance-estate` | Compliance Radar (L1–L14) & Leases | Toggleable Module (18/30) | `Governance & Legal` | `false` |
| `agency-multitenant` | Agency Sub-Accounts & Signed Snapshots | Toggleable Module (19/30) | `Marketing & Agency` | `false` |
| `ngo-funds-grants` | NGO Funds (SKR42), § 10b Receipts, Grants & Stipends | Toggleable Module (20/30) | `NGO & Nonprofit` | `false` |
| `ngo-courses-zpp` | NGO Courses, ZPP § 20 SGB V Packets & USC Check-Ins | Toggleable Module (21/30) | `NGO & Nonprofit` | `false` |
| `ngo-outreach-chapters` | NGO Chapters, Volunteers & Outreach CRM | Toggleable Module (22/30) | `NGO & Nonprofit` | `false` |
| `ngo-social-syndicator` | Event Broadcast, Channel Pings, Group Relay & Banner Guard | Toggleable Module (23/30) | `Growth & Cross-Industry` | `false` |
| `ngo-ads-studio` | Google/Meta Ads Pacing, 14d Learning Guard & Hash-Locked Media Gate | Toggleable Module (24/30) | `Growth & Cross-Industry` | `false` |
| `ngo-watch-knowledge` | Verified Quote Gate, AEO Safety, Anti-Spam Watch & Field-Device Watchdog | Toggleable Module (25/30) | `Growth & Cross-Industry` | `false` |
| `statera-forge` | Statera Forge (Maintainer Control Plane) | Toggleable Module (26/30) | `Platform Engineering & Governance` | `false` |
| `workspace-studio` | Workspace Studio & Org Tools | Toggleable Module (27/30) | `Community & Governance` | `false` |
| `decision-inbox` | Decision Inbox & Attention Filter | Toggleable Module (28/30) | `Communications & CRM` | `false` |
| `prompt-commons` | AI Commons & Spare-Credit Prompt Queue | Toggleable Module (29/30) | `Community & Governance` | `false` |
| `upgrade-consolidation` | Upgrades & Release Consolidation | Toggleable Module (30/30) | `Community & Governance` | `false` |

### 15 Vertical Starter Profiles (`crates/statera-core/src/modules/profiles.rs`)

- **`minimal-books`** — Minimal German Books & Core Workspace (`de_skr03`)
- **`community-custom`** — Custom Organization Base (`de_skr03`)
- **`hospitality-starter`** — Restaurant & Venue Essentials (`de_skr03`)
- **`hospitality-de`** — Hospitality & Multi-Venue Gastro (`de_skr03`)
- **`ghost-kitchen-de`** — Ghost Kitchen & Delivery-Only Brand (`de_skr03`)
- **`fine-dining-de`** — Fine Dining & Wine Bistro (`de_skr03`)
- **`ngo-verein-de`** — NGO, Charity & Gemeinnuetziger Verein (`de_skr42`)
- **`ngo-international`** — International Nonprofit & Chapter Network (`de_skr42`)
- **`community-chapter-de`** — Community & Multi-City Chapter Hub (`de_skr42`)
- **`university-lab-de`** — University Chair, Research Lab & Institute (`de_uni_drittmittel`)
- **`agency-crm`** — Marketing Agency & Client Operations (`de_skr03`)
- **`retail-pos`** — Retail Shop & Offline Edge POS (`de_skr03`)
- **`services-trades`** — Services, Trades & Field Ops (`de_skr03`)
- **`manufacturing-mrp`** — Manufacturing & Multi-Level BoM (`de_skr04`)
- **`property-estate`** — Property, Leases & Holding GmbH (`de_skr04`)

---

## 3. Critical Entry Points & Verification Gates

| Concern | Canonical Files |
|---|---|
| Auth, Passkey-only, CSRF, Origin & `de_prod` latch | `crates/statera-cli/src/web/auth.rs`, `passkey_routes.rs`, `origin_security.rs`; `crates/statera-store/src/auth/` |
| Module Gating (HTTP / `/json/2/` / MCP / SSE) | `crates/statera-cli/src/web/module_gate.rs`, `json2.rs`, `mcp/mod.rs`, `v3_api/mod.rs`, `v2_api/bootstrap.rs` |
| German Tax, 38-col DATEV DUO, ELSTER, GoBD Z3 | `crates/statera-store/src/german/datev_gobd_elster.rs`, `datev_duo.rs`, `steuerberater_pack.rs`, `tax_suite.rs` |
| E-Invoicing (XRechnung 3.0.2, ZUGFeRD 2.3) & 3-Stage Mahnung | `crates/statera-store/src/german/xrechnung.rs`, `einvoice_parse.rs`, `mahnung_einvoice.rs`, `pdf_mahnung.rs`; `crates/statera-cli/src/v3_api/mahnung_einvoice_api.rs` |
| Native Excel (`.xlsx`), Tantivy Search & OpenUI Studio | `crates/statera-cli/src/v3_api/xlsx_api.rs`, `global_search.rs`, `generative_ui_api.rs`; `ui/app/src/openui/` |
| Mail OAuth2 (`XOAUTH2` + `lettre` MIME) | `crates/statera-cli/src/transports/mail_oauth.rs`, `mail_oauth_http.rs`, `mail_mime.rs` |
| POS, BSI TSE, DSFinV-K 2.3, Kassenmeldung & Gutscheine | `crates/statera-core/src/hospitality.rs`; `crates/statera-store/src/tse/`, `slice9/pos_floor.rs`, `gutschein_store/` |
| Local Companion Bridges (Loopback Only) | `deploy/bridges/aqbanking_bridge.py` (`:18490`), `deploy/bridges/eric_sidecar.py` (`:18491`) |
| Signed Audit Chain, Vault & DR Restore | `seal.rs`, `secret_io.rs`, `db/verify.rs`, `cli/dr_bundle.rs` |
| Extension Store Registry & CI | `cartridges/registry.toml`, `cartridges/removed.toml`, `cartridges/revoked.toml`, `cartridges/REGISTRY-SCHEMA.md`, `.github/workflows/cartridge-registry-ci.yml` |

### Formal Proofs & Single-Source Specifications (`specifications/` + `proof/`)
- **Specifications (`specifications/`):** 6 single-source `*.toml` specs checked by `scripts/spec_synth.py --check`.
- **Proof Modules (`proof/` + `proof/generated/`):** 55 proof modules, 527 machine-checked theorems, 0 unproven axioms.
- **Verification Command:** `bash proof/check.sh` and `statera verify --oracle proof`.

### Quick Verification Gates
```bash
node scripts/i18n_check.mjs && node ui/app/scripts/ui_honesty_check.mjs && bash proof/check.sh
cd ui/app && npm test && npx tsc -b && npm run build && cd ../..
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --features wasm,postgres -- -D warnings
cargo test --locked --workspace --no-fail-fast
```
