# The Statera Doctrine — Rebuilding Odoo's Real Moat the DHH / Omarchy Way

> **"Every machine, anywhere, anything, super fast. Compatible with literally anything. Agent-first. Formally proved from top to bottom."**

Before writing Rust, we reverse-engineered **Odoo 20.0 Community** down to its core runtime (`odoo/orm/`, `odoo/http/`, `odoo/addons/base/models/ir_*.py`, `addons/web/controllers/json.py`, and all 671 manifests) to separate **what makes Odoo a €5B juggernaut** from **20 years of Python/XML debt**.

If you blindly rewrite Odoo as hardcoded Rust structs and static screens, you get a fast toy that **loses Odoo's moat**. Statera preserves every single atom of Odoo's real moat—and pushes it 10× further through the **DHH / Omarchy philosophy**, **Agent-First design**, **Lean 4 self-verification**, and **IWinter Post-Quantum Security**.

---

## 1. What Odoo's Real Moat Actually Is (Verified in Odoo 20.0 Internals)

Stripped of legacy baggage, Odoo won because of **six irreducible primitives**:

1. **One Shared Business Graph, Zero Duct Tape:** Every app (`CRM → Sales → Inventory → POS → Manufacturing → Accounting → Events → HR → Website`) shares the *same atomic database* (`res.partner`, `product`, `account.move`, `stock.move`, `mail.thread`). One customer booking atomically updates contacts, inventory, invoicing, and ledger—no Zapier glue, no 12 disconnected SaaS silos.
2. **Universal Query, View & Machine Algebra (`domains.py` + `ir_ui_view` + `ir_actions` + `/json/1/`):** Every business model automatically gets the exact same composable filter algebra (`Domain`), `search_read`, `read_group` pivots, and declarative views (**List, Form, Kanban, Calendar, Pivot, Graph**). In Odoo 20.0 (`addons/web/controllers/json.py`), every human UI route `/odoo/<path>` even mirrors directly to a bearer-authenticated machine route `/json/1/<path>`.
3. **Zero-Fork Runtime Extensibility (`ir_model.py` + `fields_properties.py` + addons):** Companies, vertical integrators, and now AI agents can add typed custom fields/properties, new models, custom automations, and vertical apps *without forking core*.
4. **Every Record Is a Living Thread (`mail.thread`, `in_deg = 44`):** Every invoice, lead, order, or customer carries its own unified timeline—emails, notes, files, approvals, field diffs, and scheduled activities right on the record.
5. **Universal Double-Entry Flow Math:** Both **money** (`account.move`) and **physical inventory** (`stock.move`) obey identical source → destination conservation laws.
6. **Plug-and-Play Global Compliance (`240 l10n_*` packs + `account_edi_ubl_cii`):** Country accounting charts (`SKR03`/`SKR04`), VAT logic, e-invoicing (XRechnung, Factur-X, PEPPOL), and audit trails drop in as modular localization packs.

---

## 2. How DHH & the Omarchy Team Would Rebuild It From Scratch

| Dimension | Odoo 20.0 (Old Way) | Statera (DHH / Omarchy × Lean × Agent-First) |
|---|---|---|
| **Runtime & Footprint** | Python 3.12 + 120 deps + Postgres + Chrome/wkhtmltopdf + ~1–2 GB RAM idle + fragile multi-minute upgrades | **One static Rust binary (~20 MB, musl)**, <50 ms boot, <30 MB RAM idle. Runs identically on a €4 VPS, Omarchy laptop, Raspberry Pi POS, macOS/Windows/Linux, or offline edge tablet. |
| **Database** | Postgres-only, 177-column monkey-patched tables, upgrade scripts fail mid-flight | **Single-file SQLite / Turso by default** ("one file = your whole company; `age1pq1` encrypted backup in 1s"), drop-in **PostgreSQL** for high-concurrency clusters. |
| **Settings & Defaults** | `res.config.settings` has **305 untyped toggles**; weeks of setup | **Opinionated Omarchy presets:** `statera init --country DE --preset hospitality` launches a legally compliant, PQ-secured, agent-ready company in <2 seconds (`statera.toml`). |
| **Extensibility (The Moat)** | Dynamic Python `_inherit` monkey-patching that breaks upgrades and weakens invariants | **Rigid Proved Core + Fluid Typed Extensions:** Core Ledger/Stock/Auth/PQC are Lean-proved Rust. Custom fields (`Properties`), custom models, localization packs (`TOML/CSV`), and **sandboxed WASM plugins (WIT)** are verified by `proof/ExtensionSafety.lean` at load time—zero plugin can ever corrupt core invariants. |
| **Compatibility ("Literally Anything")** | Bespoke JSON-RPC + OWL SPA lock-in | Every model automatically speaks **5 native interfaces**: (1) **MCP + JSON CLI** (`statera mcp`), (2) **Clean REST/OpenAPI + Domain Query/Pivot**, (3) **Odoo `/json/1/` compatibility adapter**, (4) **Open standards** (XRechnung/UBL/CII/PEPPOL, DATEV/GoBD/SAF-T, CalDAV/CardDAV/IMAP/SMTP/Webhooks/WhatsApp bridges, Parquet/CSV/SQLite), (5) **WASM Component plugins** in any language (Rust, Python, Go, TS, Zig). |
| **UI Experience** | Heavy OWL JS SPA bundle, sluggish clicks, mouse-heavy | **Two razor-sharp shells from one declarative view schema:** (1) **Zero-bloat SSR/HTMX web UI** (instant loads, keyboard-first `Cmd+K`, works on any browser/phone), and (2) **Native GPU Rust desktop/POS app (`Rune`, GRIP A35)** auto-themed from Omarchy `colors.toml` with offline POS mode. |
| **AI & Agents** | Bolted-on Enterprise chat buttons with unsafe write surfaces | **Agent-First from the kernel up:** Every object/action/state machine is self-describing (`statera describe` / MCP), every agent gets **Lean-proved capability bounds** (`proof/AgentGate.lean`: company scope, euro ceiling, simulation-first `--simulate`, zero mutation of posted records, zero self-escalation), and every record's **Living Thread** unifies humans + AI agents + email/WhatsApp with 1-click approvals. |
| **Trust & Security** | Imperative Python checks (`stock.quant` has 0 SQL constraints); classical TLS | **Self-proving Lean 4 everywhere** (Ledger, Inventory, RBAC/RLS, Agent Gate, Extension Safety, PQC Policy) + **IWinter PQC by default** (`X25519MLKEM768` TLS 1.3, `ML-DSA-65` GoBD audit chains, `age1pq1` backups, `Trivy = 0`). |

---

## 3. Pushing the Moat Forward: The Three New Superpowers Odoo Cannot Copy

### A. Universal Compatibility — "Runs Anywhere, Connects to Literally Anything"
- **Edge & Offline-First Native:** Because Statera is a single Rust binary backed by SQLite/Turso with `ML-DSA-65`-signed append-only event logs, a restaurant POS terminal, delivery van tablet, or branch laptop runs **full Statera locally with zero internet** and syncs cryptographically verified ledger/stock deltas back over Tailscale or `X25519MLKEM768` TLS.
- **Zero-Friction Data Sovereignty:** Every table is directly queryable via standard SQL, exportable to Parquet/CSV/DATEV/XRechnung/SQLite snapshot, and migrates from Odoo Community via an explicit, lossless, Lean-checked importer (`statera import odoo --verify`).
- **Polyglot WASM Extensions:** Anyone in the open-source ecosystem can publish a Statera module in Rust, TypeScript, Python, or Go compiled to a **WASM Component**—sandboxed by `wasmtime`, memory-isolated, and capability-gated by Lean-checked policies.

### B. True Agent-First Architecture — "Soma for Business"
- **Zero-Guessing Introspection:** Any AI agent connecting via `statera mcp` or `statera describe --json` receives the exact business graph: active companies, models, typed fields, valid state transitions, current open workflows, and its own exact capability ceiling.
- **Simulate-Before-Commit (`--simulate`):** Agents execute arbitrary multi-step business plans (parse invoice PDF → match PO → verify stock receipt → draft journal entry → check VAT) inside an isolated dry-run transaction, producing a verifiable diff and a 1-click approval card for the owner.
- **Mathematically Bounded Autonomy (`proof/AgentGate.lean`):** Business owners can safely let autonomous agents run 24/7 because the **Lean 4 kernel** proves that no prompt injection or hallucination can:
  - read or write outside the agent's assigned company,
  - auto-approve/post above its configured minor-unit spend ceiling without human co-sign,
  - mutate or delete any posted/finalized financial or inventory record,
  - escalate its own permissions or bypass simulation mode.
- **Zero-Token Deterministic Core:** Accounting postings, VAT math, stock conservation, EDI generation, and rule engines use **zero LLM calls**. AI is invoked exclusively at messy human-world boundaries (documents, emails, chats, forecasting, custom workflow authoring).

### C. Self-Proving System — "Lean 4 Everywhere"
Every layer of Statera proves itself via kernel-checked Lean 4 theorems (`proof/check.sh`, zero `sorryAx`) bound to Rust via codegen, **Aeneas** (Rust MIR → Lean 4), and an executable Lean differential oracle:

1. `proof/Ledger.lean` — Double-entry conservation ($\sum \text{debits} = \sum \text{credits}$), integer-only minor units, GoBD posted immutability, locked fiscal periods, balanced reversals, multi-company wall.
2. `proof/Inventory.lean` — Double-entry physical unit conservation across locations, no negative stock, finalized immutability, multi-company wall.
3. `proof/SecurityPqc.lean` — Unified RBAC + multi-company row-level isolation (Odoo 20.0 `ir.access` formalized), IWinter PQC non-downgrade gate (`X25519MLKEM768`, `ML-DSA-65`, `age1pq1`, `Trivy = 0`), append-only PQ-signed audit chain.
4. `proof/AgentGate.lean` — Scoped agent delegation, monetary auto-approve ceilings requiring human co-sign above cap, simulation zero-mutation guarantee, no posted-record tampering, no self-escalation.
5. `proof/ExtensionSafety.lean` — Safe zero-fork extensibility: custom fields, localization data packs, and WASM plugins cannot shadow protected core namespaces, weaken core conservation/security invariants, or drop live data columns without an explicit verified migration.
6. `statera verify` (Runtime Self-Proof) — One command anyone (owner, auditor, Finanzamt, or AI agent) runs on a live instance to verify every `ML-DSA-65` hash-chain link, global trial balance, inventory conservation, active PQC TLS posture, and schema integrity in milliseconds.

---

## 4. The One-Line Litmus Test (DHH / Omarchy Taste Gate)

Before any feature enters Statera, it must pass all four checks:
1. **Does it preserve or amplify Odoo's unified-graph moat** (no siloed duct tape)?
2. **Does it boot in milliseconds on a single machine with sane defaults** (zero 305-toggle bloat)?
3. **Can both a human at a keyboard and an AI agent via MCP operate it cleanly and safely**?
4. **Does its critical invariant have a zero-`sorryAx` Lean 4 proof and zero classical crypto downgrade**?
