# Statera — Clean-Room Odoo 20.0 Enterprise Parity & DHH / ONCE Suite Architecture

> **Clean-room IP rule:** Zero proprietary Odoo Enterprise (`OEL-1.0`) source code is inspected or copied. Every Enterprise capability below is specified strictly from public Odoo 20.0 release documentation (`odoo.com/documentation/20.0/`, released 2026-09-24), public statutory standards (EN 16931 / XRechnung 3.0, ISO 20022 CAMT.053, DATEV EXTF, GoBD, KassenSichV/DSFinV-K), and open-source OCA / DHH / Omarchy ecosystems—keeping Statera 100% cleanly **`MIT OR Apache-2.0`**.

> **Primary-Source Research Companion:** See [2026-12-06-odoo20-enterprise-delta-and-connectors.md](2026-12-06-odoo20-enterprise-delta-and-connectors.md) (29 KB live verification by Grok `xhigh` over `odoo.com/page/editions`, September 2026 release notes, OCA `19.0`/`20.0` branches, and 37signals/companion license headers). Key verified updates baked into Slice S2:
> - **Campfire has an official MIT Rust port:** `basecamp/once-campfire-rust`.
> - **Odoo 20.0 reality:** Timesheets are in Community (`hr_timesheet`, `sale_timesheet`); Field Service was discontinued & folded into Planning; OCA `20.0` Enterprise replacement branches are still empty scaffolds (huge Statera timing window!).
> - **License boundary:** AGPL/GPL companions (`DocuSeal`, `Paperless-ngx`, `Listmonk`, `Vaultwarden`, `Zammad`) run in separate containers across HTTP (`POST /threads/hooks/{source}`); MIT-permissive analytics uses `Umami`; `Cal.diy` carries a non-production README notice.
> - **Universal Connector Contract (`statera.thread/1`):** One HMAC-SHA256-authenticated endpoint (`POST /threads/hooks/{source}`) using email as universal join key; verified events are immediately anchored into Statera's `ML-DSA-65` GoBD audit chain (companions don't need to speak PQ!).

---

## 1. The Architectural Principle: Never Rebuild What DHH & OSS Already Perfected

Odoo Enterprise locks ~25 apps behind per-user SaaS rent. Rather than rewriting 25 mediocre clone apps inside one bloated monolith, Statera splits them cleanly into **three buckets**:

| Bucket | Ownership | Examples | Why |
|---|---|---|---|
| **A. Formally Verified Rust Core** | Built natively in Statera + proved in Lean 4 | Full Double-Entry Accounting (Parent Accounts, Bank Reconciliation, Assets/Depreciation, Multi-Ledger/UStVA, GoBD Audit Chain, DATEV EXTF, XRechnung/ZUGFeRD, CAMT.053, SEPA pain.001), Inventory & Valuation, Sales/Purchase/Subscriptions, POS + BSI TSE (KassenSichV/DSFinV-K), Unified RBAC + Multi-ID Partners, Agent-First MCP (`AgentGate`) | Conservation laws, legal tax compliance, and transactional atomicity MUST live inside one Lean-verified Rust core. |
| **B. DHH / ONCE / Self-Hosted Companion Suite** | 1st-class native connectors (`statera connectors`) running right beside Statera on **ONCE / Omarchy Server** | **Campfire** (`basecamp/once-campfire`, MIT) = Discuss/Livechat · **Fizzy** (`basecamp/fizzy`) = Projects/Kanban/Timesheets · **Writebook** (`basecamp/writebook`, MIT) = Enterprise Knowledge & eLearning · **DocuSeal** (`docusealco/docuseal`, AGPL-3.0) = Enterprise Sign · **Paperless-ngx** (`paperless-ngx/paperless-ngx`, GPL-3.0) = Enterprise Documents + OCR → AI-drafted vendor bills · **Cal.com** (`calcom/cal.diy`, MIT) = Enterprise Appointments · **Listmonk** (`knadh/listmonk`, AGPL-3.0) = Email/Marketing · **Vaultwarden** (`dani-garcia/vaultwarden`, GPL-3.0) = Secrets/Passkeys | Zero wheel-reinvention; every tool is best-in-class, runs as an independent ONCE / Omarchy cartridge, and connects to Statera via shared webhooks, SSO/Tailscale, shared contacts, and the Living Record Timeline. |
| **C. Optional `Pons` Bridge & Funded Conversion** | `statera-pons` plugin (`proof/BridgeSafety.lean`) | Long-tail OCA & niche industry addons (PLM, Quality, Fleet, Rental, niche localizations) | Tier 1 static CSV compiler today; Tier 2 sandboxed bridge + Tier 3 funded Rust/WASM conversion factory. |

---

## 2. Odoo 20.0 Enterprise Feature Parity Matrix (Released 2026-09-24)

| Odoo 20.0 Enterprise Capability | Statera Strategy | Slice | Formal / Compliance Invariant |
|---|---|---:|---|
| **Full Accounting** (Parent Accounts, Auto-Reconcile, Assets, Tax Reports, Fiscal Lock) | **Rust Core** (`statera-core` + `statera-store`) | S1–S2 | `Ledger.lean` + `Idempotency.lean` (exact integer minor units, document-level EN 16931 VAT == Ledger VAT == UStVA) |
| **German E-Invoicing & Banking** (XRechnung/ZUGFeRD, CAMT.053, DATEV EXTF, GoBD, SEPA) | **Rust Core** (`german.rs`, built-in clean-room SKR03/04) | S1–S2 | `Idempotency.lean` (`apply(apply(s,c),c) = apply(s,c)` on bank tx IDs & supplier VAT+invoice #) |
| **Odoo 20 AI Agents & MCP** | **Rust Core** (`statera mcp`, `--simulate`) | S1 | `AgentGate.lean` (beats Odoo 20's unproved Python MCP with Lean-checked ceilings, human co-sign & zero live mutation on simulate) |
| **Multi-ID Partners** (VAT, Steuernummer, DUNS, PEPPOL ID) | **Rust Core** (`partners` schema) | S1 | Stored cleanly without 136-column bloat |
| **Documents (Enterprise)** | **Connector → Paperless-ngx** + agent bill drafting | S2 | Paperless webhook → `statera mcp` `--simulate` draft bill → 1-click human post |
| **Sign (Enterprise)** | **Connector → DocuSeal** | S2 | Signed PDF hash anchored in `ML-DSA-65` audit chain |
| **Discuss / Livechat** | **Connector → Campfire (ONCE, MIT)** | S2 | Approval cards & posted-entry alerts stream to Campfire rooms |
| **Project / Kanban / Planning** | **Connector → Fizzy (37signals)** | S2 | Confirmed sales orders auto-spawn Fizzy cards |
| **Knowledge / eLearning** | **Connector → Writebook (ONCE, MIT)** | S2 | Company SOPs & manuals self-hosted natively |
| **Appointments (Enterprise)** | **Connector → Cal.com (MIT)** | S2 | Booking webhook creates Statera partner + draft invoice |
| **Email & Marketing Automation** | **Connector → Listmonk** | S3 | Dynamic segments synced from Statera query algebra |
| **Inventory, Barcode, Valuation, MRP** | **Rust Core** (`statera-core::inventory`) | S3 | `Inventory.lean` (double-entry mass conservation, zero negative stock) |
| **POS & Restaurant Tills (German KassenSichV)** | **Rust Core + Certified TSE** (fiskaly / Swissbit + DSFinV-K export) | S4 | Note per Fable review: Statera's `ML-DSA-65` audit chain proves tamper-evidence, while German tills legally require a BSI-certified TSE + DSFinV-K export |
| **Studio (Custom Fields/Views/Automations)** | **Rust Core Typed Properties + Signed WASM (WIT)** | S5 | `ExtensionSafety.lean` (signed extensions, protected namespaces, lossless migrations) |
| **Helpdesk / Subscriptions / Field Service / Approvals** | **Rust Core Workflows + Self-Hosted Connectors** | S5 | Lean state-machine proofs + `AgentGate.lean` approval ceilings |

---

## 3. Architectural Refinements Incorporated from Fable Advisory Review (2026-12-06)

1. **Idempotency as a First-Class Formal Invariant (`proof/Idempotency.lean`):** Every external command (CAMT.053 bank transaction ID, supplier VAT + invoice number, MCP request ID, POS receipt ID) is deduplicated atomically inside the SQLite transaction (`seen_commands`), proving `apply(apply(s, c), c) = apply(s, c)`.
2. **EN 16931 Document-Level VAT Conservation (`proof/Idempotency.lean`):** One canonical pure function `summarize_de_invoice` computes half-up bucket VAT totals shared identically by XRechnung XML, double-entry Ledger postings, and monthly UStVA reporting—eliminating per-line rounding drift.
3. **Executable Lean 4 Differential Oracle (`proof/Oracle.lean`):** Closes the Lean-model-to-Rust-program gap immediately by feeding identical test vectors to compiled Rust and `lean --run proof/Oracle.lean` inside `statera verify --lean-oracle proof/Oracle.lean`.
4. **SQLite WAL Single-Writer Serialization First:** Matches our Lean 4 sequential transaction model identically without Postgres Read-Committed write-skew hazards; Postgres mode (Slice S5) will explicitly require `SERIALIZABLE` isolation with idempotent retry.
5. **Clean-Room German SKR03/SKR04 Chart (Zero LGPL Bundling):** Built-in SKR03 accounts are authored cleanly from public German HGB/DATEV standard numbering (100% `MIT OR Apache-2.0`); `statera pons pack` stays a local user-run tool for external Odoo CSV packs.
6. **Honest German Legal Boundary for POS:** Statera's `ML-DSA-65` hash chain + `age1pq1` backups + `X25519MLKEM768` TLS enforce post-quantum GoBD tamper-evidence; German cash registers additionally integrate a BSI-certified TSE (fiskaly/Swissbit) + DSFinV-K export in Slice S4 (pilot-ready immediately alongside Lightspeed tills booking daily totals into Statera).
7. **Key-Rotation History & Checkpoint Architecture:** `audit_keys` tracks `key_id`, `alg`, and `prev_key_id` so 10-year GoBD audits remain cryptographically verifiable across future key rotations and algorithm upgrades.
