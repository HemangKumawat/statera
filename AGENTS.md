# Statera — Agent Operations Contract (Omarchy Ground-Truth Discipline)

Claude, Gemini, Cursor, Codex, Grok, or local models: read this before modifying a Statera repo or live instance.

## 1. First 10 Seconds — Run the Sensor, Don't Guess
```bash
statera --db <path> doctor           # Ground truth: ledger verify, active modules, banks, CLIs, ops pulse, OPEN AGENT NOTES
statera --db <path> verify           # Signed audit chain + double-entry balance + external 0600 key check
statera commands --json              # Self-describing CLI catalog (every command, args, examples, safety class)
statera --db <path> agent manifest   # Live company-scoped HTTP routes, /json/2/ models & installed x_* extension schemas
```
Check `open_agent_notes` in `statera doctor` first — that is the live queue of fixes, ideas, and gripes left by the business owner or previous agents. When you resolve one, mark it resolved via `statera agent notes --resolve <id>` or `POST /api/v3/agent/notes/{id}/resolve`.

## 1.5 Three Documentation Trees (Split by Audience)
- **`AGENTS.md` + `.statera/notes/`** — for agents developing Statera's Rust/UI/formal source code.
- **`skills/statera/` + `skills/statera-make-*/`** — for an organization owner's OWN AI agent operating or onboarding raw data (`skills/statera/raw-data-intake.md`) into a live Statera instance (linked automatically into Claude, Codex, Antigravity, Cursor, OpenCode & Pi via `statera agent skills-link`, and embedded in the binary + MCP resources `statera://skills/statera` and `statera://skills/raw-data-intake`).
- **`specifications/`** — Single-source formal specifications compiled deterministically into both `proof/generated/` and `crates/statera-core/src/verified_kernels/` (`--check` enforced in `proof/check.sh` & CI).

## 2. Three-Layer Modularity (Where New Code Belongs)
- **Core Ledger (`core-ledger`, Always On):** Auth, role-based access control, SKR03/04/42 double-entry GL, GoBD Vault, tamper-evident signed audit chain. **NEVER** relax a core invariant without updating its formal proof in `proof/`.
- **Toggleable Workspace Modules (30 First-Party Modules + 1 Always-On `core-ledger`):** `inbox-crm`, `support-desk`, `meeting-crm`, `growth-automation`, `hospitality-pos`, `reservations-host`, `delivery-aggregators`, `omarchy-workflows`, `voice-blackbox`, `reputation-reach`, `social-autopilot`, `venue-edge-ops`, `science-lab-ops`, `banquet-events`, `inventory-mrp`, `projects-field`, `team-hr-de`, `compliance-estate`, `agency-multitenant`, `ngo-funds-grants`, `ngo-courses-zpp`, `ngo-outreach-chapters`, `ngo-social-syndicator`, `ngo-ads-studio`, `ngo-watch-knowledge`, `statera-forge`, `workspace-studio`, `decision-inbox`, `prompt-commons`, `upgrade-consolidation`. Shipped in the single binary, toggled per company via `statera module enable|disable|profile` (online gift vouchers live inside `hospitality-pos` / `banquet-events`).
- **Installable / Removable Extension Packs:**
  - Vertical extensions: `cartridges/<slug>/manifest.toml` (pure-declarative `x_*` namespaced record schemas, views, and shareable OpenUI mini-apps — zero executable code in core)
  - German bank drivers: `cartridges/banks/<slug>/bank.toml` (HTTPS-only, IBAN/BLZ auto-detect, GitHub auto-download + release signature verification)
  - Service & BYO-AI connectors: `cartridges/services/<slug>/service.toml` (sandboxed `claude` zero-tool CLI login, local/LAN `Ollama`, BYO HTTPS API keys in `0600` external vault)

## 3. Hard Floor (Never Optimize Away)
- **File size:** Every `.rs`, `.ts`, `.tsx`, `.css` file stays `<= 500 LOC`. Split cleanly by domain.
- **Secrets:** Never put API keys, bank PINs, or passwords in SQLite, git, or logs. External secrets live in `0600` vault files outside SQLite.
- **No silent deletes in accounting/POS:** Pre-payment voids go through `void_pos_table_item` (`pos_void_audit` + signed audit chain); posted moves only reverse via offsetting journal moves.
- **Draft-only AI default:** In-app AI buttons (`POST /api/v3/ai/assist`) run on the user's own CLI login / local Ollama / BYO key and **only produce drafts** — never auto-send external email/WhatsApp or mutate the ledger.
- **Verify before claiming done:** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `node scripts/i18n_check.mjs`, `node ui/app/scripts/ui_honesty_check.mjs`, `tsc -b && vite build`, and check the live rendered UI in a real browser.

## 4. Reference Notes Index (Read Only the One You Need)
- [01-architecture-rings.md](.statera/notes/01-architecture-rings.md) — Crate map & module boundaries
- [02-add-bank-or-service.md](.statera/notes/02-add-bank-or-service.md) — 3-step recipe to add/swap any German bank or service driver
- [03-debug-and-fix-playbook.md](.statera/notes/03-debug-and-fix-playbook.md) — Fast triage for POS/TSE, KDS, FinTS/EBICS, and WAL locks
- [04-invariants-and-facts.md](.statera/notes/04-invariants-and-facts.md) — Executable ground-truth checks (`FACTS` discipline)
- [05-agent-safety-envelope.md](.statera/notes/05-agent-safety-envelope.md) — Outbound gates, secret vault, and recovery
- [06-problem-solution-ontology-and-reactive-assurance.md](.statera/notes/06-problem-solution-ontology-and-reactive-assurance.md) — First-principles conceptual lens: Problem → Solution ontology, Pareto niches, 3-band assurance gates, and reactive UIs
