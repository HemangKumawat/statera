# Statera

> **The formally verified, post-quantum Rust ERP.**  
> Clean-room, Omarchy/DHH-style open-source (`MIT OR Apache-2.0`) successor to Odoo 19.0 / 20.0 (Community + Enterprise feature parity).

*Statera* (Latin: precision balance scale) is built on one physical principle: **a business is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory mass and FIFO valuation layers equal the GL stock account to the cent. Posted legal documents and hard lock dates never move backward. Half-open reservations never double-book a hall or serialized asset. Cash drawers reconcile to the cent. Cryptographic transport, backups, and audit trails resist both classical and quantum adversaries from day one.

Instead of 20 years of dynamic Python/XML monkey-patching (`account.move` at 9,530 LOC / 177 columns in Odoo 20.0) guarded only by imperative runtime checks, **Statera** is:

1. **Lean 4 Everywhere (Self-Proving System):** **100 kernel-checked Lean 4 theorems across 15 proof modules (`0 sorryAx`, `0 warnings`)** covering double-entry conservation, stock mass, FIFO valuation `SUM(layers) == GL`, monotonic 5-tier lock dates, local unreconcile (killing `odoo#279278` & `odoo#266543`), straight-line depreciation, subscriptions & collection locks, half-open venue/asset reservations, POS + German BSI TSE, AgentGate safety (`agent_cannot_self_escalate`), WASM extension isolation, Pons clean-room license firewall, and `/json/2/` read-only bearer scoping — continuously cross-checked against the compiled Rust binary via a live **16-case Lean 4 differential oracle** (`proof/Oracle.lean`).
2. **Pure Rust, Single-Binary Simplicity (DHH / Omarchy / ONCE Style):** `#![forbid(unsafe_code)]`, zero clippy warnings under BeautifulRust strict pedantic lints, single release binary (`dist/statera`), SQLite WAL single-writer first, 100% `basecamp/once`-compatible cartridge (`Dockerfile`, `/up`, `/storage`, `/hooks/*`), native **Odoo 19/20 `POST /json/2/<model>/<method>`** Bearer-scoped API + `GET /web/version`, Omarchy Server BBS door (`statera door`), and a native GPU desktop/POS cockpit (`ui/rune/` via `anomalyco/rune` with live Omarchy `colors.toml` theming).
3. **Post-Quantum Native (IWinter Security Baseline):** Mandatory hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), real NIST FIPS 204 `ML-DSA-65` (`fips204`) signed SHA3-256 append-only GoBD audit chains, `age1pq1` (`ML-KEM-768 + X25519`) encrypted backups, and `0` CRITICAL/HIGH CVEs across both `Cargo.lock` and `ui/rune/Cargo.lock` (`Trivy = 0`).

---

## Layout

### Architecture, Doctrine & Clean-Room Odoo 19/20 Reverse Engineering (`docs/`)
- [docs/re/01-accounting-fiscal-banksync.md](docs/re/01-accounting-fiscal-banksync.md) — Clean-room Odoo 19.0/20.0 Enterprise Accounting, 5-tier lock dates, bank reconciliation graph, fixed assets/deferrals, German fiscal compliance, and verified failure modes F1–F10.
- [docs/re/02-mrp-wms-valuation-quality.md](docs/re/02-mrp-wms-valuation-quality.md) — Clean-room Odoo 19.0/20.0 Enterprise Valuation (Standard/AVCO/FIFO + landed costs), WMS/GS1-128/FEFO, MRP BoMs/by-products/subcontracting/PLM, Quality/Maintenance, and verified failure modes #1–#14.
- [docs/re/03-studio-subs-payroll-ai.md](docs/re/03-studio-subs-payroll-ai.md) — Clean-room Odoo 19.0/20.0 Enterprise Studio typed replacement, Subscriptions/proration/collection locks, German Payroll legal boundary (DATEV LODAS), Helpdesk/Rental overlap, and Odoo 19/20 native AI/MCP vs Statera `AgentGate`.
- [docs/re/04-pons-orm-views-transpiler.md](docs/re/04-pons-orm-views-transpiler.md) — Ground-truth 18→19→20 ORM delta (`models.Constraint`, `Domain`, `ir.access`, OWL 3), exact `/json/2/` API protocol, empirical 655-addon Tier 1/2/3 census, and `statera pons inspect` blueprint.
- [docs/STATERA-DOCTRINE.md](docs/STATERA-DOCTRINE.md) · [docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md](docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md) · [docs/OMARCHY-AND-PLUGIN-ROADMAP.md](docs/OMARCHY-AND-PLUGIN-ROADMAP.md) · [docs/ARCHITECTURE-MAP.md](docs/ARCHITECTURE-MAP.md) · [docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md](docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md) · [docs/odoo20-manifest-graph.json](docs/odoo20-manifest-graph.json).

### Verified Code, Proofs & UI
- `proof/` — **100 kernel-checked Lean 4 theorems across 15 modules (`0 sorryAx`, `0 warnings`) + 16-case executable differential oracle**:
  - [Ledger.lean](proof/Ledger.lean) (8) · [Inventory.lean](proof/Inventory.lean) (6) · [SecurityPqc.lean](proof/SecurityPqc.lean) (8) · [AgentGate.lean](proof/AgentGate.lean) (6) · [ExtensionSafety.lean](proof/ExtensionSafety.lean) (6) · [BridgeSafety.lean](proof/BridgeSafety.lean) (6) · [Idempotency.lean](proof/Idempotency.lean) (6) · [ApprovalAndUstva.lean](proof/ApprovalAndUstva.lean) (6) · [Commerce.lean](proof/Commerce.lean) (6) · [PosTse.lean](proof/PosTse.lean) (6) · [ReconcileAndLocks.lean](proof/ReconcileAndLocks.lean) (10) · [ValuationAndMrp.lean](proof/ValuationAndMrp.lean) (10) · [SubscriptionsAndRental.lean](proof/SubscriptionsAndRental.lean) (10) · [PonsStaticSafety.lean](proof/PonsStaticSafety.lean) (6) · [Oracle.lean](proof/Oracle.lean) · [check.sh](proof/check.sh).
- `crates/` — `#![forbid(unsafe_code)]` Rust workspace (`statera-core`, `statera-pqc`, `statera-store`, `statera-cli`), `23/23` unit tests passing, `0` clippy warnings, `0` Trivy CVEs.
- `ui/rune/` — Standalone native GPU desktop & POS cockpit (`statera-ui`, `#![forbid(unsafe_code)]`, `0` clippy warnings, `0` Trivy CVEs) built on `anomalyco/rune` with live Omarchy `colors.toml` theming and `--html` static export.
- `Dockerfile` + `hooks/{pre-backup,post-restore}` — 100% `basecamp/once`-compatible container cartridge (`port 80`, `/up`, `/storage`).

## Quick Start (`dist/statera`)

```bash
# 1. Verify all 100 Lean 4 theorems (0 sorryAx, 0 warnings)
bash proof/check.sh

# 2. Initialize a German company (clean-room SKR03 + ML-DSA-65 audit keys)
./dist/statera --db ./company.db init --name "My GmbH" --country DE --preset hospitality

# 3. Order-to-Cash, POS + BSI TSE + DSFinV-K, and German Tax Exports
./dist/statera --db ./company.db product add --sku BNQ-01 --barcode 4006381333931 --name "Banquet" --price-minor 25000 --vat-bps 1900 --cost-minor 10000
./dist/statera --db ./company.db stock seed --product 1 --location 1 --qty 20
./dist/statera --db ./company.db order create --reference SO-2026-001 --buyer "Guest GmbH" --product-id 1 --qty 4 --unit-net-minor 25000 --vat-bps 1900
./dist/statera --db ./company.db order confirm --id 1
./dist/statera --db ./company.db order deliver --id 1 --src 1 --dest 2
./dist/statera --db ./company.db order invoice --id 1 --period 202612 --xml-out ./so-001.xml
./dist/statera --db ./company.db pos open --opening-cash-minor 20000
./dist/statera --db ./company.db pos sell --session-id 1 --key "pos:1" --amount-minor 11900 --method cash \
  --tse-serial "BSI-K-TR-0404-2026" --tse-counter 1 --tse-sig "MEUCIQ..." --tse-certified-bsi
./dist/statera --db ./company.db pos close --session-id 1 --period 202612
./dist/statera --db ./company.db pos dsfinvk-export --out-dir ./dsfinvk

# 4. Slice S5 Enterprise Core: Monotonic Locks, Assets, FIFO Valuation, Subscriptions, Venue Reservations & Pons Inspect
./dist/statera --db ./company.db locks set --fiscalyear 20251231 --tax 20261130 --hard 20251231
./dist/statera --db ./company.db asset create --name "Espresso Machine" --acquisition-minor 100000 --periods 3
./dist/statera --db ./company.db asset depreciate --id 1 --period 202612
./dist/statera --db ./company.db fifo receive --key "fifo:in:1" --product 1 --qty 10 --val-minor 50000
./dist/statera --db ./company.db fifo issue --key "fifo:out:1" --product 1 --qty 4
./dist/statera --db ./company.db fifo summary --product 1   # proves SUM(layers) == GL Stock 3980
./dist/statera --db ./company.db sub create --customer "Partner GmbH" --plan "Pro" --recurring-minor 10000
./dist/statera --db ./company.db sub bill --id 1 --period 202612
./dist/statera --db ./company.db reserve book --asset-id 101 --asset-name "Ballroom A" --customer "Event" --start-ms 1000 --end-ms 2000
./dist/statera pons inspect /path/to/odoo-addon --format json --strict   # exit 3 on OEEL-1/OPL-1

# 5. Live Self-Proof (16/16 Lean 4 Oracle), Odoo /json/2/ API, 9-Tool MCP, Omarchy Door & Rune Cockpit
./dist/statera --db ./company.db verify --json --lean-oracle proof/Oracle.lean
./dist/statera --db ./company.db auth mint-token --email ops@example.de --role admin --token my_secret
./dist/statera --db ./company.db serve --port 8080   # /up, /, /web/version, POST /json/2/{model}/{method}, POST /threads/hooks/{source}
./dist/statera --db ./company.db mcp                 # 9 stdio MCP tools bounded by AgentGate.lean
./dist/statera --db ./company.db door                # Omarchy Server BBS door
```
