# Statera

> **The local-first, modular, AI-native open-source operating system for real organizations.**
> Single Rust binary (`MIT OR Apache-2.0`) unifying double-entry accounting, CRM, inbox & calm email, document vault, point-of-sale & reservations, German statutory compliance (`GoBD`, `SKR03`/`SKR04`/`SKR42`/`Drittmittel`, `DATEV`, `ELSTER`, `BSI TSE`), edge infrastructure ops, and a self-hosted AI support desk — modularized for Restaurants, Nonprofits (`e.V.`), Universities & Research Labs, Agencies, Trades, Manufacturing & Holding Groups.

*Statera* (Latin: precision balance scale) is built on one physical principle: **an organization is a set of conservation laws and state machines.** Money is conserved across double-entry accounts. Inventory mass and FIFO valuation layers equal the GL stock account to the cent. Posted legal documents and hard lock dates never move backward. Half-open venue/asset reservations never double-book. Automations never loop infinitely or violate EU DSGVO opt-outs. Cash drawers reconcile to the cent. Encrypted transport, backups, and tamper-evident audit chains protect your organization from day one.

1. **Formally Verified Core:** Every critical business invariant — double-entry balance, EN 16931 VAT conservation, passkey progressive auto-seal, temporary staff access leases & break-glass diagnostics, signed OTA A/B rollback, AI support desk prompt quarantine & OTP gating, German tax & audit readiness (`UStVA`, `Bewirtung 70/30`, `GWG`, `§ 19 UStG`, `Kassenminusprüfung`, `Lückenprüfung`, Benford, read-only auditor role), HGB consolidation, `Ist` cash-basis VAT, FX revaluation, AVCO/FIFO stock equality, labor-law caps, retention vs crypto-shredding, bank sync idempotency, non-destructive Calm Mail screening, delivery aggregators, declarative `*.toml` workflows, sandboxed extensions, and AI spend bounds — is machine-checked in `proof/` (`bash proof/check.sh`, 527 theorems across 55 modules, 0 unproven axioms, 594 live differential test vectors).
2. **True Three-Layer Modularity & 50 Signed Extension Packs:** Single stripped binary (`#![forbid(unsafe_code)]`, 0 Clippy warnings, every source file ≤ 500 LOC, 0 container CVEs), SQLite WAL (optional PostgreSQL 16+ `SERIALIZABLE`), adaptive browser & PWA workspace (`EN`/`DE`/`HI`/`AR` + Chalk/Obsidian themes + offline write protection), **31 toggleable workspace modules** enforced server-side across REST, `/json/2/`, and MCP, **15 one-click organization profiles** (`hospitality-starter`, `hospitality-de`, `ghost-kitchen-de`, `fine-dining-de`, `ngo-verein-de`, `ngo-international`, `community-chapter-de`, `university-lab-de`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`, `community-custom`, `minimal-books`), **50 cryptographically signed extension packs**, **15 German bank drivers** (including local `AqBanking`/`Hibiscus`), and **16 BYO-AI & service connectors**.
3. **AI-Native Control Plane:** Embedded runtime agent skills (`skills/statera/`, `statera-make-cartridge`, `statera-make-workflow`) linked into your local CLI agents via `statera agent skills-link`, self-describing `statera commands --json`, `GET /llms.txt`, live company-filtered `GET /api/v1/agent/manifest.json`, **82-tool + 8-resource MCP server** over both stdio (`statera mcp`) and remote HTTP (`POST /api/v3/mcp`), 22-model `/json/2/` CRUD + `read_group`, `statera agent make`, headless `statera agent look`, and 1-click **Agent Handoff Packet**.
4. **Modern Cryptography & Self-Verifying Backups:** Mandatory TLS 1.3 encrypted transport, signed SHA3-256 `GoBD` audit chains, signed tax-advisor exports & extension packs, and encrypted disaster-recovery bundles with automated `--verify-restore`.

---

## Layout

- `specifications/` — Single-source formal specifications (`*.toml`) compiled deterministically into both `proof/generated/` and `crates/statera-core/src/verified_kernels/` (zero drift enforced in CI).
- `proof/` — Machine-checked formal verification suite (`bash proof/check.sh`).
- `skills/` — Embedded runtime agent skills (`statera agent skills-link`) and MCP `statera://skills/statera`.
- `AGENTS.md` & `.statera/notes/` — Contributor Agent Operations Pack, live `statera doctor`, and Owner ↔ Agent Reference Notes.
- `cartridges/` — **50 signed extension packs** (`cartridges/registry.toml`), **15 German bank drivers** (`cartridges/banks/`), **16 BYO-AI & service connectors** (`cartridges/services/`), and **15 declarative `*.toml` workflows** (`cartridges/workflows/`).
- `crates/` — `#![forbid(unsafe_code)]` four-crate Rust workspace (core business kernels, cryptography crate, persistence store, and unified server/CLI), every `.rs/.ts/.tsx/.css` file ≤ 500 LOC.
- `ui/app/` & `ui/rune/` — Embedded React SPA + native desktop cockpit.
- `Dockerfile`, `hooks/`, `deploy/` — Reproducible rootless multi-arch `FROM scratch` container (`linux/amd64` + `linux/arm64`), Omarchy, ONCE & German AqBanking packaging.

---

## Quick Start

### 3-Second Demo (Auto-Seals on First Owner Passkey)
```bash
statera demo --port 8080
```

### Option A: Single Multi-Arch Container (`Podman` / `Docker` / `ONCE`)
```bash
# Multi-arch (linux/amd64 + linux/arm64), FROM scratch distroless image, non-root 1000:1000, 0 CVEs
podman run -d --name statera \
  -p 127.0.0.1:8432:8080 \
  -v statera-data:/storage \
  -e STATERA_HOST_PORT="8432" \
  -e STATERA_COMPANY="My Organization GmbH" \
  -e STATERA_COUNTRY="DE" \
  -e STATERA_WEBHOOK_SECRET="$(openssl rand -hex 32)" \
  ghcr.io/statera-os/statera:0.12.0
# Open http://localhost:8432
```

### Option B: Linux Native Install (`deploy/omarchy/install.sh`)
```bash
bash deploy/omarchy/install.sh
```

### Option C: CLI, Modularity, Verification & AI-Native Control Plane
```bash
# 1. Run formal verification suite (527 theorems across 55 modules, 0 drift)
bash proof/check.sh

# 2. Initialize a clean organization & start the server
statera --db ./company.db init --name "My Organization GmbH" --country DE
statera --db ./company.db serve --host 127.0.0.1 --port 8432 --fiscal-mode dev_sandbox

# 3. Link embedded AI agent skills & inspect live capabilities
statera agent skills-link
statera agent mcp-config --url http://127.0.0.1:8432
statera commands --json
statera --db ./company.db agent manifest
statera --db ./company.db doctor
statera --db ./company.db mcp

# 4. Modular profiles, 50 signed extension packs & self-verification
statera --db ./company.db module profile community-chapter-de
statera cartridges registry --query community
statera --db ./company.db module upload cartridges/addon-hotel-pms/manifest.toml
statera --db ./company.db verify --json
```

---

## Open-Source Core Foundations & Companion Adapters

Statera stays strictly `MIT OR Apache-2.0` with zero copyleft code linked into the core binary — adopting battle-tested open-source libraries directly in-process while integrating GPL/AGPL tools strictly as external native sidecars:

- **[OpenUI (`@openuidev/react-lang`)](https://github.com/thesysdev/openui)** (`thesysdev/openui`, `MIT`) — token-efficient OpenUI Lang generative UI runtime powering Statera's **Ask & Build · Generative Studio** (`⌘J`) with closed Zod-validated interactive components (live KPI pulses, charts, tables, interactive German VAT event calculators, checklists, and one-click pinnable mini-apps; zero outbound telemetry).
- **[Tantivy](https://github.com/quickwit-oss/tantivy)** (`quickwit-oss/tantivy`, `MIT`) — pure-Rust full-text BM25 + fuzzy search engine backing unified `⌘K` global search across inbox, documents, reservations, customers, invoices, and events.
- **[Lettre](https://github.com/lettre/lettre)** (`lettre/lettre`, `MIT`) — RFC 5322 MIME email & attachment composition paired with Statera's native Gmail / Microsoft 365 OAuth 2.0 (`PKCE S256` + `XOAUTH2`), DNS-pinned SSRF guard, and modern TLS 1.3.
- **[rust_xlsxwriter](https://github.com/jmcnamara/rust_xlsxwriter)** (`Apache-2.0`) & **[calamine](https://github.com/tafia/calamine)** (`MIT`) — pure-Rust zero-C native Excel `.xlsx` multi-sheet export (Accounting Journal/SuSa/Bills, Contacts, Banquet, Inventory) and spreadsheet contact import with formula-injection neutralization.
- **[TailRemote](https://tailremote.com/)** ([`LewisOrton/tailremote`](https://github.com/LewisOrton/tailremote), `AGPL-3.0`, external native C sidecar) — default zero-install browser remote desktop host (`0.5 MB` native C/TailRTC binary over Tailscale `:7443` & LAN, 4K 120fps HEVC/H.264, Display P3 & 10-bit HDR10, Arch/Omarchy Wayland + macOS + Windows, PipeWire audio, virtual displays, Wake-on-LAN).
- **[Apollo](https://github.com/ClassicOldSong/Apollo) / [Sunshine](https://github.com/LizardByte/Sunshine) / [Wolf](https://github.com/games-on-whales/wolf) / [Selkies](https://github.com/selkies-project/selkies) / [RustDesk](https://github.com/rustdesk/rustdesk) / [JetKVM](https://github.com/jetkvm/kvm) / [PiKVM](https://github.com/pikvm/pikvm) / [NanoKVM](https://github.com/sipeed/NanoKVM)** — external GPU streaming, unattended support, and out-of-band hardware IP-KVM sidecars orchestrated via Statera's passkey-gated Remote Desk & IP-KVM console.
- **[AqBanking](https://www.aquamaniac.de/) / [Hibiscus](https://www.willuhn.de/products/hibiscus/)** — optional local German FinTS/HBCI & EBICS bridge sidecar (`cartridges/banks/de-aqbanking-hibiscus-bridge/`).
