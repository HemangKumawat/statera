# Research Dossier 09 — Open Banking, Open Security Frameworks & the "Stark Varg" Industrial-Simple Design System

> **Date:** 2026-12-07 · **Target:** Statera (Unified Clean-Room Rust ERP + Growth CRM for Omarchy / ONCE / Self-Hosters)  
> **Core Principle:** Zero closed banking brokers, zero carrier/SaaS tax, formally verified security & invariants (Lean 4 + Rust), and **Stark Varg** Scandinavian-industrial visual clarity designed so a 65-year-old business owner can run their entire business in 3 taps while power-users & AI agents get full keyboard/CLI/MCP mastery underneath.

---

## 1. Open Banking, Payments & German/EU Fiscal Frameworks

### 1.1 Protocol Stack (No Vendor Lock-In)
| Layer | Open Standard / Protocol | Target Region / Use | Best OSS / Reference Projects (Verified 2026-12-07) | Statera Architecture |
|---|---|---|---|---|
| **Direct Retail/SMB Bank Sync (DE)** | **FinTS 3.0 / HBCI** | German Sparkassen, Volksbanken, DKB, ING, Comdirect (direct bank connection, zero SaaS fee!) | `raphaelm/python-fints` (`437★`, `LGPL-3.0`), `nemiah/phpFinTS` (`168★`, `MIT`), `jschyma/open_fints_js_client` (`135★`, `Apache-2.0`), `aqbanking/aqbanking` (`86★`), `GiroCrab/GiroCrab` (`397★`, `GPL-3.0`) | Clean-room Rust FinTS 3.0 sidecar/adapter emitting normalized bank statement lines into Statera GL |
| **Corporate / Mittelstand Treasury (DACH/FR)** | **EBICS 3.0** (X.509 2048-bit+, XML BTF, multi-signature) | High-volume German/French/Swiss corporate accounts | EBICS 3.0 spec + ISO 20022 BTF envelopes | Optional enterprise module for multi-signer bulk SEPA runs |
| **EU Open Banking APIs (PSD2 → PSD3/PSR)** | **Berlin Group NextGenPSD2 / XS2A** (`AIS` + `PIS`, SCA) | 2,500+ EU banks | **Enable Banking** / **GoCardless Bank Account Data (ex-Nordigen)** (`actualbudget/actual`, `30.7k★`, `MIT` proves self-hosted bank sync works cleanly!) | Pluggable `BankFeedAdapter` trait: FinTS direct OR Enable Banking / GoCardless PSD2 OR manual ISO 20022 import |
| **Universal Bank Statement & Payment Wire Format** | **ISO 20022** (`camt.053` statements, `camt.054` intraday notifications, `pain.001` SEPA Credit Transfer, `pain.008` SEPA Direct Debit) | All SEPA / EU banks (100% standard, zero bank API needed as fallback!) | Standard ISO 20022 XML schemas (`urn:iso:std:iso:20022:tech:xsd:...`) | **Native pure-Rust `camt.053` parser + `pain.001`/`pain.008` generator** feeding Statera's Lean-proved reconciliation engine (`ReconcileAndLocks.lean`) |
| **Double-Entry Ledger Architecture Ref** | Immutable balanced postings + strict serializable accounts | Financial core safety | `tigerbeetle/tigerbeetle` (`17.6k★`, `Apache-2.0`), `formancehq/ledger` (`1.5k★`, `MIT`) | Statera SQLite WAL + Lean-4-proved `Ledger.lean` (integer minor units, zero floats, `SUM(dr) == SUM(cr)`) |
| **German POS Fiscalization** | **KassenSichV + BSI TR-03153 TSE + DSFinV-K 2.4 → 3.0** (mandatory 2029, voluntary 2028) | German restaurants, retail, hospitality | **Fiskaly Cloud TSE** (BSI-certified API) + **Swissbit / Epson USB Hardware TSE** (zero monthly cloud fee!) | `TseProvider` trait: Hardware TSE (local USB/SD) OR Fiskaly Cloud TSE; `PosTse.lean` proves zero unstamped receipts |
| **German E-Invoicing & Tax Filing** | **EN 16931 / XRechnung 3.0 / ZUGFeRD 2.3**, **DATEV EXTF Buchungsstapel**, **ELSTER ERiC** | Mandatory German B2B e-invoicing (2025–2028) & Steuerberater handoff | Native XML/CSV generation + official ELSTER ERiC C-library bridge | XRechnung 3.0 already built in S3; add ZUGFeRD PDF/A-3 hybrid + DATEV EXTF CSV + ELSTER UStVA XML export |
| **Card / Instant Payments** | **SEPA Instant / EPC QR Code (`BCD` GiroCode)**, **Wero (EPI)**, **Stripe / Mollie / SumUp** | 0%-fee bank transfer QR on every invoice + card terminals | Pure-Rust EPC QR SVG generator (zero dependencies!) + signed webhook adapters | Every Statera invoice embeds a scannable **SEPA GiroCode QR** automatically — instant €0-fee bank payment! |

### 1.2 Key Banking Security Invariants (To Prove in Lean 4)
1. **Idempotent Bank Statement Import:** `(bank_account_id, bank_tx_ref_hash)` unique key guarantees re-importing overlapping `camt.053` / FinTS / PSD2 windows NEVER duplicates a bank line or double-reconciles an invoice.
2. **Payment Initiation Dual-Control (`pain.001`):** Outbound SEPA payment batches above threshold require Passkey/WebAuthn step-up approval (`ApprovalAndUstva.lean`) and generate an immutable `ML-DSA-65`-signed batch hash before leaving Statera.
3. **Closed-Period Immutability:** Bank reconciliation can NEVER backdate into a `hard_lock_date` period (`ReconcileAndLocks.lean`).

---

## 2. Open Security, Identity, Policy & Supply-Chain Frameworks

Every component below is verified active (`pushed 2026-12`), open-source, and permissive/compatible with self-hosted Omarchy / ONCE deployments:

| Security Layer | Best Open-Source Framework | Stars & License (Verified) | Why It Fits Statera |
|---|---|---|---|
| **Passwordless Authentication** | **`kanidm/webauthn-rs`** + **`pocket-id/pocket-id`** | `729★` `MPL-2.0` · `10.6k★` `BSD-2-Clause` | Pure-Rust FIDO2/Passkeys (Face ID / Touch ID / YubiKey) natively inside Statera, plus optional `Pocket ID` OIDC SSO on Omarchy Server. Zero passwords for older business owners to forget or get phished! |
| **Formally Verified Authorization (ABAC/RBAC)** | **`cedar-policy/cedar`** | `1,932★` `Apache-2.0` | **Written in Rust AND formally verified in Lean 4!!** Replaces Odoo's fragile `ir.model.access`/`ir.rule` AND GHL's opaque 40-toggle permission matrix with mathematically decidable, auditable authorization policies (e.g., *"Waiter can ring POS + view today's tables, NEVER export customer list or alter lock dates"*). |
| **Post-Quantum Cryptography (Transport & Audit)** | **`rustls/rustls`** (`X25519MLKEM768`) + **`fips204`** (`ML-DSA-65`) + **`str4d/rage`** (`age1pq1`) | `7.9k★` `Apache-2.0/MIT` · `3.7k★` `Apache-2.0` | Already wired in `statera-pqc` (IWinter baseline): quantum-safe TLS, quantum-safe audit log & snapshot signatures, quantum-safe encrypted backups. |
| **Database Encryption at Rest** | **`sqlcipher/sqlcipher`** (AES-256-CBC + HMAC-SHA512 + Argon2id KEK) | `7,348★` `BSD-3-Clause` | Optional full-DB encryption at rest so even a stolen disk or snapshot backup leaks zero PII or financial records. |
| **Secrets & Credential Vaulting** | **`openbao/openbao`** or native **`age` + Envelope KEK** | `9.5k★` `MPL-2.0` · `24.8k★` `BSD-3-Clause` | OAuth tokens (Meta, Google, FinTS, Stripe, TSE keys) stored encrypted-at-rest with zero plaintext `.env` files on disk. |
| **Perimeter / Brute-Force / Bot Shield** | **`crowdsecurity/crowdsec`** + built-in Rust token-bucket rate limiter | `15.9k★` `MIT` | Protects public booking pages, `/t/collect`, webhook endpoints, and `/json/2/` API against credential stuffing and scraping without Cloudflare lock-in. |
| **Supply-Chain & Reproducible Releases** | **`sigstore/cosign`** + **CycloneDX SBOM** + **Trivy zero-CVE gate** | `6.5k★` `Apache-2.0` | Every release container (`ghcr.io/hemangkumawat/statera:x.y.z`) and static musl binary ships signed with Cosign + verifiable SBOM + `0 CRITICAL/HIGH` CVEs. |
| **DSGVO / GoBD Data Governance** | **Native Lean-4-Proved Consent + Cryptographic Erasure** | `MIT OR Apache-2.0` | Art. 15 full JSON export per contact, Art. 17 right-to-erasure (crypto-shredding PII while preserving GoBD 10-year immutable financial totals!), and mathematical consent gates before any CAPI/email/SMS/WhatsApp send. |

---

## 3. The "Stark Varg" × DHH / Omarchy Design System ("Radical Simplicity for Every Business Owner")

### 3.1 Visual DNA — Stark Varg Industrial Precision
Inspired by **Stark Future's Stark Varg** Scandinavian industrial engineering language:
- **Two First-Class Themes (1-click toggle, saved per user, OS-aware):**
  1. **`STARK OBSIDIAN` (Dark / Cockpit Mode):**
     - Canvas: Deep Matte Obsidian `#09090B`, Elevated Surface `#111114`, Machined Hairline Border `#232329` (`1px solid`).
     - Primary Ink: Bone White `#F4F4F5`, Secondary Steel `#A1A1AA`.
     - **Single High-Voltage Accent:** Stark Signal Crimson `#E11D48` (or `#EF233C`) reserved strictly for primary actions, live alerts, and active telemetry indicators; Emerald `#10B981` only for verified money/proofs (`ML-DSA-65 PASS`, `PAID`, `BALANCED`).
  2. **`STARK CHALK` (Daylight / Sunlit Counter & Older-Owner Mode):**
     - Canvas: Clinical Matte Chalk `#F7F7F5`, Card Surface `#FFFFFF`, Crisp Machined Border `#D4D4D8`.
     - Primary Ink: Pure Carbon `#0A0A0C` (`>16:1` WCAG AAA contrast — razor sharp on bright restaurant tablets, older eyes, or outdoor screens!).
     - Same restrained Stark Crimson `#D90429` surgical accent — zero rainbow gradients, zero neon AI slop, zero visual clutter.
- **Typography & Numbers:**
  - Structural Geometric/Neo-Grotesque sans (`Inter` / system geometric sans) with crisp uppercase micro-labels (`letter-spacing: 0.08em`) like CNC-etched instrument panels.
  - **Tabular Monospace Numerals (`font-variant-numeric: tabular-nums`)** on every Euro amount, invoice total, stock count, booking time, and proof counter so columns align like aerospace telemetry.
- **Mechanical, Zero-Lag Motion:**
  - Zero bouncy/playful JS animations. Instant server-rendered HTML + crisp `120ms cubic-bezier(0.2, 0, 0, 1)` hardware-snap transitions.

### 3.2 Dual-Mode Simplicity: "Grandpa Mode" + "Power Cockpit" on the Exact Same Engine
Hemang's key requirement: **an older business owner (restaurant owner, baker, craftsman, local venue manager) must find it dead-simple on day 1 — ZERO ERP/CRM jargon, ZERO 40-tab menus!**

| Principle | GoHighLevel / Odoo Failure | Statera "Stark Varg × DHH" Solution |
|---|---|---|
| **Home Screen** | 15+ sidebar tabs, 40+ sub-menus, confusing "Opportunities / Funnels / Workflows / Journal Entries" jargon | **5 Plain-Language Daily Actions ("Today" View):** `1. Inbox` · `2. Bookings` · `3. Deals` · `4. Money & POS` · `5. Verify & Backup` — huge readable touch targets (`≥48px`), big clear numbers: *"Today's Revenue · Open Bookings · Unread Messages · Unpaid Invoices"*. |
| **Progressive Disclosure** | Forces every user to stare at Ad Manager, SaaS Rebilling, SKR04 account codes, and 95 endpoints | **Simple Mode (Default)** hides accounting codes, raw webhooks, and workflow DAG nodes behind 1-click presets (*"New Wedding Booking"*, *"Send Invoice with GiroCode QR"*, *"Close Cash Register"*). Toggle **`Pro / Engineer Mode`** (or press `Ctrl+K`) to unlock Double-Entry GL, FIFO layers, Workflow DAGs, Pons Inspector, MCP Console, and Lean 4 Proofs! |
| **Zero-Password Login** | Passwords forgotten weekly, brittle 2FA codes | **Passkey Face ID / Touch ID** (`webauthn-rs`) — tap thumb, you're in. |
| **Instant Plain-Language Feedback** | Cryptic `422 UnprocessableEntityException` or silent failures | Clear Stark banners with exact next action: *"Room 'Seeterrasse' is already booked 14:00–18:00 — pick 18:00 or 'Gartensaal'"*. |
| **Keyboard + Touch Parity** | Either desktop-only ERP or mobile-crippled SaaS | Full touch-friendly zero-JS HTML for iPad/phone at the restaurant counter + Vim/Command-Palette (`Ctrl+K`) + native `Rune` GPU cockpit + `TERM=linux` BBS door for Omarchy power users. |
