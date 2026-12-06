# Statera

> **The formally verified, post-quantum Rust ERP.**  
> Clean-room, Omarchy/DHH-style open-source (`MIT OR Apache-2.0`) successor to Odoo 20.0 (Community + Enterprise feature parity).

*Statera* (Latin: precision balance scale) is built on one physical principle: **a business is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory is conserved across locations. Posted legal documents never silently mutate. Cash drawers reconcile to the cent. Tenants never cross boundaries. Cryptographic transport, backups, and audit trails resist both classical and quantum adversaries from day one.

Instead of 20 years of dynamic Python/XML monkey-patching (`account.move` at 9,530 LOC / 177 columns in Odoo 20.0) guarded only by imperative runtime checks, **Statera** is:

1. **Lean 4 Everywhere (Self-Proving System):** **64 kernel-checked Lean 4 theorems across 10 proof modules (`0 sorryAx`, `0 warnings`)** covering double-entry conservation, stock mass conservation, post-quantum admission, AgentGate safety, WASM extension isolation, Pons bridge boundaries, transactional idempotency, human approval + UStVA, Order-to-Cash commerce, and POS + German BSI TSE cash-drawer invariants — continuously cross-checked against the compiled Rust binary via a live 10-case Lean 4 differential oracle (`proof/Oracle.lean`).
2. **Pure Rust, Single-Binary Simplicity (DHH / Omarchy / ONCE Style):** `#![forbid(unsafe_code)]`, zero clippy warnings under BeautifulRust strict pedantic lints, single `9.7 MB` release binary (`dist/statera`), SQLite WAL single-writer first, 100% `basecamp/once`-compatible cartridge (`Dockerfile`, `/up`, `/storage`, `/hooks/*`), Omarchy Server BBS door (`statera door`), and a native GPU desktop/POS cockpit (`ui/rune/` via `anomalyco/rune` with live Omarchy `colors.toml` theming).
3. **Post-Quantum Native (IWinter Security Baseline):** Mandatory hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), real NIST FIPS 204 `ML-DSA-65` (`fips204`) signed SHA3-256 append-only GoBD audit chains, `age1pq1` (`ML-KEM-768 + X25519`) encrypted backups, and `0` CRITICAL/HIGH CVEs across both `Cargo.lock` and `ui/rune/Cargo.lock` (`Trivy = 0`).

---

## Layout

- [docs/STATERA-DOCTRINE.md](docs/STATERA-DOCTRINE.md) — How DHH & the Omarchy team rebuild Odoo's true moat: single-binary universal runtime, SQLite WAL + Postgres path, WASM + typed extensibility, compatible with literally anything, and Agent-First from the kernel up.
- [docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md](docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md) — Clean-room Odoo 20.0 Enterprise parity matrix (released 2026-09-24), Fable advisory refinements, and the DHH / ONCE / self-hosted companion suite (`Campfire` / `once-campfire-rust`, `Fizzy`, `Writebook`, `DocuSeal`, `Paperless-ngx`, `Cal.diy`, `Listmonk`, `Vaultwarden`, `Umami`).
- [docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md](docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md) — Grok `xhigh` primary-source audit of Odoo 20.0 editions, OCA `19.0`/`20.0` branches, companion license boundaries, and the `statera.thread/1` HMAC-SHA256 webhook protocol.
- [docs/OMARCHY-AND-PLUGIN-ROADMAP.md](docs/OMARCHY-AND-PLUGIN-ROADMAP.md) — Official Omarchy Server (`plans/server.md` BBS door + `MyOwnDataCenter/Server` App Store) integration roadmap and the 3-tier `Pons` (`statera-pons`) Odoo plugin compatibility bridge & funded Rust/WASM conversion factory.
- [docs/ARCHITECTURE-MAP.md](docs/ARCHITECTURE-MAP.md) — Ground-truth reverse-engineering map of Odoo 20.0 Community (671 modules, 34 apps, 362 core models, 1,080 core ACLs, SQL gaps, German `l10n_de` anatomy), Adopt-Before-Building OSS audit, 4-layer Lean 4 verification stack, IWinter PQC contract, and dependency-sliced build DAG.
- [docs/odoo20-manifest-graph.json](docs/odoo20-manifest-graph.json) — Extracted clean architectural metadata graph of all 671 Odoo 20.0 Community manifests (zero LGPL code).
- `crates/` — `#![forbid(unsafe_code)]` Rust workspace (`statera-core`, `statera-pqc`, `statera-store`, `statera-cli`), `18/18` unit tests passing, `0` clippy warnings, `0` Trivy CVEs.
- `ui/rune/` — Standalone native GPU desktop & POS cockpit (`statera-ui`, `#![forbid(unsafe_code)]`, `0` clippy warnings, `0` Trivy CVEs) built on `anomalyco/rune` with live Omarchy `colors.toml` theming and `--html` static export.
- `Dockerfile` + `hooks/{pre-backup,post-restore}` — 100% `basecamp/once`-compatible container cartridge (`port 80`, `/up`, `/storage`).
- `proof/` — **64 kernel-checked Lean 4 theorems across 10 proof modules (`0 sorryAx`, `0 warnings`) + executable 10-case differential oracle**:
  - [proof/Ledger.lean](proof/Ledger.lean) (8) · [proof/Inventory.lean](proof/Inventory.lean) (6) · [proof/SecurityPqc.lean](proof/SecurityPqc.lean) (8) · [proof/AgentGate.lean](proof/AgentGate.lean) (6) · [proof/ExtensionSafety.lean](proof/ExtensionSafety.lean) (6) · [proof/BridgeSafety.lean](proof/BridgeSafety.lean) (6) · [proof/Idempotency.lean](proof/Idempotency.lean) (6) · [proof/ApprovalAndUstva.lean](proof/ApprovalAndUstva.lean) (6) · [proof/Commerce.lean](proof/Commerce.lean) (6) · [proof/PosTse.lean](proof/PosTse.lean) (6) · [proof/Oracle.lean](proof/Oracle.lean) · [proof/check.sh](proof/check.sh).

## Quick Start (`dist/statera`)

```bash
# 1. Verify all 64 Lean 4 theorems (0 sorryAx, 0 warnings)
bash proof/check.sh

# 2. Initialize a German company (clean-room SKR03 + ML-DSA-65 audit keys)
./dist/statera --db ./company.db init --name "My GmbH" --country DE --preset hospitality

# 3. Order-to-Cash: Product -> Stock -> Quote -> Confirm -> Deliver -> EN 16931 XRechnung Invoice
./dist/statera --db ./company.db product add --sku BNQ-01 --barcode 4006381333931 --name "Banquet" --price-minor 25000 --vat-bps 1900 --cost-minor 10000
./dist/statera --db ./company.db stock seed --product 1 --location 1 --qty 20
./dist/statera --db ./company.db order create --reference SO-2026-001 --buyer "Guest GmbH" --product-id 1 --qty 4 --unit-net-minor 25000 --vat-bps 1900
./dist/statera --db ./company.db order confirm --id 1
./dist/statera --db ./company.db order deliver --id 1 --src 1 --dest 2
./dist/statera --db ./company.db order invoice --id 1 --period 202612 --xml-out ./so-001.xml

# 4. POS + German KassenSichV BSI TSE + Z-Report + DSFinV-K Export
./dist/statera --db ./company.db pos open --opening-cash-minor 20000
./dist/statera --db ./company.db pos sell --session-id 1 --key "pos:1" --amount-minor 11900 --method cash \
  --tse-serial "BSI-K-TR-0404-2026" --tse-counter 1 --tse-sig "MEUCIQ..." --tse-certified-bsi
./dist/statera --db ./company.db pos close --session-id 1 --period 202612
./dist/statera --db ./company.db pos dsfinvk-export --out-dir ./dsfinvk

# 5. German Tax & Audit Exports (UStVA, DATEV EXTF, SEPA pain.001, GoBD Z3)
./dist/statera --db ./company.db ledger ustva --period 202612
./dist/statera --db ./company.db ledger datev-export --out ./datev.csv
./dist/statera --db ./company.db ledger gobd-export --out-dir ./gobd-audit

# 6. Passkey/Bearer Auth, Pons Tier-1 Compiler, age1pq1 Backup, Omarchy Door, Live MCP & Web UI
./dist/statera --db ./company.db auth register-passkey --credential-id cred-1 --email ops@example.de --role admin --public-key-hex deadbeef
./dist/statera --db ./company.db verify --json --lean-oracle proof/Oracle.lean   # 10/10 Rust <-> Lean 4 oracle match
./dist/statera --db ./company.db backup --out ./backup.age
./dist/statera --db ./company.db door
./dist/statera --db ./company.db mcp
./dist/statera --db ./company.db serve --port 8080   # /up, /, /json/1/*, POST /threads/hooks/{source}

# 7. Native Rune GPU Cockpit (live Omarchy colors.toml theme or static --html export)
./dist/statera --db ./company.db describe --json > ./snapshot.json
STATERA_SNAPSHOT_JSON=./snapshot.json cargo run --manifest-path ui/rune/Cargo.toml -- --html ./cockpit.html
```
