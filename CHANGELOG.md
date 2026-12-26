# Changelog

All notable changes to **Statera** are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.16.0] - 2026-12-26

### Added
- **Bilingual Documentation & German Compliance Pack (`docs/compliance-de/`):**
  - Editable 5-chapter BStBK/AWV-structured `MUSTER-VERFAHRENSDOKUMENTATION.md`.
  - Validated Windows-1252 `DATEV EXTF v700` (`v13`, 38-column DUO) SKR03 sample file (`EXTF_Buchungsstapel_SKR03_Muster.csv`) with complete field guide.
  - `KassenSichV`, `§ 146a Abs. 4 AO` ELSTER Kassenmeldung, and `DSFinV-K 2.3` operations checklist.
  - DSGVO Art. 28 AVV, Art. 30 VvV, and Art. 32 TOMs template pack explaining the no-AVV advantage of pure self-hosting.
  - 2-page German University Lab DSB & Personalrat brief (`HOCHSCHULE-DSB-KURZPROFIL.md`).
- **Production Self-Hosting & 10-Minute Migration Guides:**
  - Copy-paste `docs/SELF-HOSTING.md` covering Docker Compose, Caddy/Nginx/Traefik TLS, `STATERA_PUBLIC_URL`, `STATERA_TRUST_PROXY=1`, `STATERA_TRUSTED_PROXY_IPS`, Tailscale Serve LAN passkeys, UID `1000:1000` bind mounts, PostgreSQL 16 `SERIALIZABLE`, and automated `--verify-restore` drills.
  - Four vendor-neutral 10-minute migration guides under `docs/migration/` (legacy Python ERPs, SaaS table-booking portals, cloud bookkeeping CSV/DATEV exports, and SaaS marketing CRMs).
- **Community Extension Pack Store & Registry Governance:**
  - `cartridges/REGISTRY-SCHEMA.md`, `cartridges/removed.toml`, and `cartridges/revoked.toml` security kill-switch schema.
  - Ready-to-clone starter template under `templates/statera-sample-cartridge/`.
  - Automated `.github/workflows/cartridge-registry-ci.yml` validating registry PRs (TOML schema, unique slugs, reserved prefixes, zero symlinks, strict `x_*` model confinement, pinned action SHAs).
- **Open-Source Community Hygiene & Bilingual Static Site:**
  - `README_de_DE.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `AI_POLICY.md`, `GOVERNANCE.md`, and `docs/launch/LAUNCH-KIT.md`.
  - Zero-bloat bilingual static landing page (`website/`) matching Statera's Chalk/Obsidian design system with interactive Quick Start tabs and Vertical Profile Switcher, deployed via `.github/workflows/deploy-docs.yml`.

### Changed
- Refreshed `README.md`, `docs/ARCHITECTURE-MAP.md`, `docs/CODEBASE_MAP.md`, `docs/ARCHITECTURE-DHH-OMARCHY-MODULARITY.md`, and `docs/OMARCHY-AND-PLUGIN-ROADMAP.md` to reflect `v0.16.0` reality: canonical repo `HemangKumawat/statera`, image `ghcr.io/hemangkumawat/statera:0.16.0`, exact module count (`1` always-on core spine + `30` toggleable workspace modules), `deploy/bridges/aqbanking_bridge.py`, and `specifications/`.
- Removed all stale references to the retired desktop shell path.

---

## [0.15.0] - 2026-12-26

### Added
- **E-Rechnung Auto-Drafting (`POST /api/v3/accounting/einvoice-import`):** One-click `XRechnung 3.0.2` and `ZUGFeRD 2.3` upload into the GoBD Document Vault with automatic draft vendor bill creation.
- **3-Stage DIN 5008 Mahnung (Dunning) & EPC GiroCode QR:** Automated overdue dunning letters (Stufe 1–3) with German DIN 5008 PDF layout, statutory dunning fees, and scannable SEPA GiroCode QR payment blocks.
- **Organization Branding & 4-Step Setup Wizard:** Persistent organization branding (`brandTheme.ts`, logo/accent/letterhead) and guided 4-step initial onboarding modal (`SetupWizardModal.tsx`).
- **OpenUI Generative Studio v3 & Keyboard Shortcuts Modal:** Live workspace data widgets (`LiveOpenUiWidgets.tsx`), global shortcut sheet (`?`), and accessible modal primitive (`Modal.tsx`).
- **AqBanking SEPA Bridge Hardening:** Expanded `deploy/bridges/aqbanking_bridge.py` with strict EPC Latin character validation, IBAN/BIC checks, and explicit `AQBANKING_ALLOW_LIVE_SEPA=1` arming gate.

---

## [0.14.0] - 2026-12-26

### Added
- **Native Pure-Rust Excel (`.xlsx`) Import & Export:** Styled multi-sheet Accounting (`Journal`, `SuSa`, `Rechnungen & Belege`), Contacts, Banquet, and Inventory exports via `rust_xlsxwriter`, plus DE/EN `.xlsx` contact import via `calamine` with 10 MiB body caps, ZIP-bomb bounds, and spreadsheet formula-injection neutralization.
- **38-Column `DATEV EXTF v700 v13` DUO Export:** Added Column 20 RFC-4122 `Beleglink` (`BEDI "<uuid>"`), Columns 21–22 `Beleginfo 1` (`Statera-Archiv` + canonical GoBD vault path), and Columns 37–38 `KOST1`/`KOST2` cost centers.
- **Configurable `Mehrzweckgutschein` GL Liability Account:** SKR-validated selection across `1718` / `1796` (SKR03) and `3272` (SKR04/SKR42) preserving historical UStVA and redemption continuity.
- **OpenUI Generative Studio v2:** Pin generated mini-apps directly onto the Overview Bento Grid and Sidebar, with `SplitCalculator`, `ProgressRing`, `FilterableTable`, `MiniKanban`, and voice-to-UI capture.

### Changed
- Upgraded all four German DIN 5008 PDF generators (`pades`, `pdf_gutschein`, `pdf_zugferd`, `steuerberater_pack`) with WinAnsi umlauts/Euro symbols and footer/QR page-spill guards.
- Eliminated CSS stacking-context traps across mobile (`390x844`), laptop (`1440x900`), and ultrawide (`3440x1440`) viewports and enabled `opt-level = "s"` + `strip` + thin LTO (~36.9 MiB stripped Core binary).

---

## [0.13.0] - 2026-12-25

### Added
- **OpenUI Generative Studio (`⌘J`):** Integrated `@openuidev/react-lang` (`MIT`) with closed Zod-validated interactive components and zero outbound telemetry.
- **Native Gmail & Microsoft 365 OAuth 2.0 (`PKCE S256` + `XOAUTH2`):** RFC 5322 MIME email composition via `lettre`, DNS-pinned SSRF egress guard, and guided mailbox setup UI.
- **Tantivy Full-Text Search (`⌘K`):** Pure-Rust BM25 + fuzzy global search across inbox, documents, contacts, reservations, invoices, and events.
- **Fiskaly Cloud TSE v2 Provisioning Helper:** Guided TSE setup and register binding endpoints.

### Changed
- Streamlined workspace navigation and setup flows across 7 UX declutter passes.
- Updated Rust workspace to pass strict Clippy lints with zero warnings.

---

## [0.12.0] - 2026-12-23

### Added
- **Three-Layer Modular Architecture & 50 Signed Extension Packs:** 1 always-on Core Spine, 30 toggleable workspace modules enforced across REST, `/json/2/`, SSE, and MCP, 15 one-click organization profiles, 15 German bank drivers, 16 BYO-AI & service connectors, and 15 signed declarative `*.toml` workflows.
- **Formal Verification & Single-Source Specs:** 527 machine-checked theorems across 55 proof modules (`bash proof/check.sh`, 0 unproven axioms, 594 live differential vectors) plus deterministic spec synthesis from `specifications/*.toml`.
- **Distroless Zero-CVE Container & TailRemote Sidecar:** Hardened multi-arch `FROM scratch` container (`1000:1000`, static `age v1.4.0`, Trivy `UNKNOWN..CRITICAL` gate before GHCR push) and external browser remote-desk sidecar support.
- **GitHub Supply-Chain Hardening:** SHA-pinned GitHub Actions across all workflows, `zizmor` static security audit, and `SECURITY.md`.
