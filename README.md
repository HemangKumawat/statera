# Statera

> **One static Rust binary for double-entry accounting, operations, and German statutory compliance — $0/seat, self-hosted, formally verified.**

[Quick Start](#quick-start) · [Self-Hosting](docs/SELF-HOSTING.md) · [German Compliance Pack](docs/compliance-de/README.md) · [Migration Guides](docs/migration/from-legacy-erp.md) · [Extension Store](cartridges/REGISTRY-SCHEMA.md) · [**Deutsch**](README_de_DE.md)

*Statera* (Latin: precision balance scale) unifies double-entry accounting (`SKR03` / `SKR04` / `SKR42` / `Drittmittel`), calm email & CRM, GoBD document vault, hospitality POS & table reservations, nonprofit & research-lab operations, and an 82-tool AI control plane inside a single `#![forbid(unsafe_code)]` Rust binary (`MIT OR Apache-2.0`).

Built on one engineering principle: **an organization is a set of conservation laws and state machines.** Debits equal credits to the cent. Posted records and lock dates never move backward. Inventory layers match the stock ledger account. Half-open room and table bookings never overlap. Outbound workflows respect EU DSGVO opt-outs and spend ceilings.

---

## Footprint & Verified Architecture

| Dimension | Measured Fact (`v0.17.0`) |
|---|---|
| **Single Binary** | ~40 MB stripped static Rust binary (`#![forbid(unsafe_code)]`, 0 Clippy warnings, every source file `<= 500` LOC) |
| **Container Image** | `ghcr.io/hemangkumawat/statera:0.17.0` — rootless `1000:1000`, `FROM scratch` multi-arch (`linux/amd64` + `linux/arm64`), 0 CVEs (Trivy gated before push) |
| **Formal Proofs** | **527 machine-checked theorems** across **55 proof modules** (`bash proof/check.sh`, 0 unproven axioms, 594 live differential test vectors) |
| **Storage** | Embedded SQLite WAL (single portable file, encrypted self-verifying backups) + optional PostgreSQL 16+ `SERIALIZABLE` parity (`--features postgres`) |
| **Workspace Modularity** | **1 always-on Core Spine** + **30 toggleable workspace modules** + **15 organization profiles** + **50 signed extension packs** |
| **Interface** | Embedded React 19 + Vite PWA (`EN` / `DE` / `HI` / `AR` RTL, Chalk & Obsidian themes, passkey WebAuthn + TOTP step-up, offline write guard) |
| **AI Control Plane** | 82-tool + 8-resource MCP server (stdio + HTTP), `/json/2/` CRUD API, `/llms.txt`, OpenUI Generative Studio (`⌘J`), Safe Draft Mode by default |
| **Cryptography** | Mandatory TLS 1.3 transport, modern cryptographic signatures over `SHA3-256` append-only audit chains & exports, hybrid encrypted disaster-recovery archives |

---

## Quick Start (60 Seconds)

### 1. Instant 3-Second Demo (Auto-Seals on First Owner Passkey)
```bash
curl -fsSL https://raw.githubusercontent.com/HemangKumawat/statera/main/install.sh | sh
statera demo --port 8080
# Open http://localhost:8080
```

### 2. Docker Compose / Podman (`FROM scratch`, 0 CVEs)
```bash
git clone https://github.com/HemangKumawat/statera.git && cd statera
cp .env.example .env
# Edit .env: set STATERA_WEBHOOK_SECRET and STATERA_PUBLIC_URL
docker compose up -d
```

Or run the published multi-arch container directly:
```bash
docker run -d --name statera \
  -p 127.0.0.1:8432:8080 \
  -v statera-data:/storage \
  -e STATERA_PUBLIC_URL="https://ops.example.de" \
  -e STATERA_TRUST_PROXY="1" \
  -e STATERA_COMPANY="Muster GmbH" \
  -e STATERA_COUNTRY="DE" \
  -e STATERA_WEBHOOK_SECRET="$(openssl rand -hex 32)" \
  ghcr.io/hemangkumawat/statera:0.17.0
```
See [docs/SELF-HOSTING.md](docs/SELF-HOSTING.md) for Caddy, Nginx, Traefik, Tailscale Serve LAN passkeys, UID `1000:1000` bind mounts, and automated encrypted `--verify-restore` drills.

### 3. CLI, Verification & AI Agent Setup
```bash
# Initialize a clean German organization and verify all invariants
statera --db ./company.db init --name "Muster GmbH" --country DE --preset de_skr03
statera --db ./company.db verify --json

# Switch workspace profile (e.g. hospitality-starter, ngo-verein-de, university-lab-de, agency-crm)
statera --db ./company.db module profile hospitality-starter

# Link embedded AI agent skills & inspect live company-scoped tools
statera agent skills-link
statera agent mcp-config --url http://127.0.0.1:8432
statera --db ./company.db doctor
```

---

## Honest Feature Readiness Matrix

Statera separates production-ready native capabilities from optional companion sidecars and planned hardware bridges:

| Readiness Tier | Included Capabilities |
|---|---|
| **Production-Ready Core & Native Modules** | Double-entry accounting (`SKR03` / `SKR04` / `SKR42` / `Drittmittel`), 38-column `DATEV EXTF v700` DUO export (`Beleglink` + `KOST1`/`KOST2`), `GoBD Z3` IDEA ZIP, `XRechnung 3.0.2` / `ZUGFeRD 2.3` E-Rechnung parsing & auto-drafting, 3-stage DIN 5008 Mahnung + EPC GiroCode QR, Fiskaly Cloud TSE v2 + `DSFinV-K 2.3` + `§ 146a Abs. 4 AO` Kassenmeldung register, POS / KDS / Table Reservations / Branded Vouchers, Calm Mail + native Gmail & Microsoft 365 OAuth2 (`XOAUTH2`), Meeting Intelligence & Promise CRM, native pure-Rust Excel (`.xlsx`) & CSV importers/exporters, Tantivy global search (`⌘K`), OpenUI Generative Studio (`⌘J`), 82-tool MCP server, and encrypted self-verifying backups. |
| **Bridge-Backed Integrations (Optional Sidecars)** | Local German FinTS 3.0 / HBCI / SEPA bank sync via `deploy/bridges/aqbanking_bridge.py` (`aqbanking-cli` / Hibiscus), official German Finanzamt ELSTER ERiC transmission via `deploy/bridges/eric_sidecar.py` (XML staging works natively with Mein ELSTER even without the sidecar), External Social Scheduler bridge, and Tailscale / TailRemote Remote Desk discovery. |
| **Registry & Audit-Ledger Modules (Hardware Bridges Planned)** | Multi-venue DSGVO CCTV & Wi-Fi compliance registries, out-of-band hardware IP-KVM power audit ledger, and Science Lab filename convention & ELN / `TRGS 510` chemical safety registry (local sensor/camera/hardware controller bridges are planned). |

> **German Tax & Legal Clarity (`§ 5 UWG`):** Statera is engineered to support GoBD-compliant bookkeeping (immutability of posted entries, gapless audit logging, Z1/Z3 export, and an editable BStBK/AWV procedural documentation template). Because GoBD compliance depends on each organization's internal processes, software cannot carry a blanket "GoBD certificate." See the [German Steuerberater, Verein & University Trust Pack](docs/compliance-de/README.md).

---

## Self-Hosted App Store & Extension Package Manager

Statera keeps its core small and predictable through a strict three-layer architecture:

1. **Core Ledger & Trust Spine (Always On):** Passkey WebAuthn + TOTP step-up, policy-enforced role access, double-entry ledger, bank reconciliation, GoBD Document Vault, and tamper-evident audit chain.
2. **30 Toggleable Workspace Modules:** Enable only what your organization needs per legal entity via `statera module enable|disable|profile` or the in-app **App Store**. Disabled modules are blocked server-side across REST, `/json/2/`, SSE, and MCP.
3. **Installable Extension Packs (`cartridges/`):** 50 signed starter packs, 15 German bank drivers, 16 BYO-AI & service connectors, and 15 declarative `*.toml` workflows. Community packs are confined to `x_*` custom models and fuel-metered zero-import WASM — they cannot mutate core ledger tables.

```bash
# Search the offline-bundled or HTTPS community registry
statera cartridges registry --query ngo

# Install a verified pack or upload a local manifest
statera --db ./company.db module upload cartridges/addon-hotel-pms/manifest.toml

# Scaffold your own community extension pack
statera cartridges init my-clinic-pack
```

Ready to publish an extension? Read [cartridges/REGISTRY-SCHEMA.md](cartridges/REGISTRY-SCHEMA.md) or clone [templates/statera-sample-cartridge/](templates/statera-sample-cartridge/).

---

## Documentation & Guides

- **Deployment:** [Self-Hosting Production Guide](docs/SELF-HOSTING.md) (Docker Compose, Caddy/Nginx/Traefik, Tailscale Serve, PostgreSQL 16 `SERIALIZABLE`, DR drills)
- **German Compliance Pack (`docs/compliance-de/`):**
  - [Index & Steuerberater Overview](docs/compliance-de/README.md)
  - [Muster-Verfahrensdokumentation (BStBK/AWV 5-Chapter Template)](docs/compliance-de/MUSTER-VERFAHRENSDOKUMENTATION.md)
  - [DATEV EXTF v700 Musterexport + Validated SKR03 CSV](docs/compliance-de/DATEV-EXTF-MUSTEREXPORT.md)
  - [KassenSichV, ELSTER Kassenmeldung & DSFinV-K Checklist](docs/compliance-de/KASSENSICHV-ELSTER-DSFINVK-CHECKLISTE.md)
  - [DSGVO Art. 28 AVV, Art. 30 VvV & Art. 32 TOMs Template](docs/compliance-de/DSGVO-AVV-TOMS-VVV-VORLAGE.md)
  - [German University Lab DSB & Personalrat Brief](docs/compliance-de/HOCHSCHULE-DSB-KURZPROFIL.md)
- **10-Minute Migration Guides:**
  - [From Legacy Python ERPs](docs/migration/from-legacy-erp.md)
  - [From SaaS Table-Booking Portals](docs/migration/from-booking-portals.md)
  - [From Cloud Bookkeeping CSV / DATEV Exports](docs/migration/from-cloud-accounting-csv.md)
  - [From SaaS Marketing CRMs](docs/migration/from-marketing-crm.md)
- **Architecture & Community:** [Architecture Map](docs/ARCHITECTURE-MAP.md) · [Codebase Map](docs/CODEBASE_MAP.md) · [Roadmap](docs/OMARCHY-AND-PLUGIN-ROADMAP.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Governance](GOVERNANCE.md) · [AI Policy](AI_POLICY.md) · [Security Policy](SECURITY.md)

---

## Open-Source Foundations

Statera is dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`) with zero copyleft code linked into the core binary:

- **In-Process Core Libraries:** [OpenUI (`@openuidev/react-lang`)](https://github.com/thesysdev/openui) (`MIT`), [Tantivy](https://github.com/quickwit-oss/tantivy) (`MIT`), [Lettre](https://github.com/lettre/lettre) (`MIT`), [rust_xlsxwriter](https://github.com/jmcnamara/rust_xlsxwriter) (`Apache-2.0`), and [calamine](https://github.com/tafia/calamine) (`MIT`).
- **Optional External Sidecars (Separate Process):** [AqBanking](https://www.aquamaniac.de/) / [Hibiscus](https://www.willuhn.de/products/hibiscus/) for local German FinTS/EBICS, official German Finanzamt ELSTER ERiC CLI wrapper, and [TailRemote](https://github.com/LewisOrton/tailremote) / [Apollo](https://github.com/ClassicOldSong/Apollo) / [Sunshine](https://github.com/LizardByte/Sunshine) / [RustDesk](https://github.com/rustdesk/rustdesk) / [JetKVM](https://github.com/jetkvm/kvm) / [PiKVM](https://github.com/pikvm/pikvm) for remote desk and hardware IP-KVM orchestration.
