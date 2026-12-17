# Statera — Agent Operations Contract (DHH × Omarchy × Ground-Truth Discipline)

Claude, Gemini, Cursor, Codex, Grok, or local models: read this before modifying a Statera repo or live instance.

## 1. First 10 Seconds — Run the Sensor, Don't Guess
```bash
statera --db <path> doctor        # Ground truth: ledger verify, active modules, banks, CLIs, ops pulse, OPEN AGENT NOTES
statera --db <path> verify        # ML-DSA-65 audit chain + double-entry balance + external 0600 key check
statera commands --json           # Self-describing CLI catalog (every command, args, examples, safety class)
statera --db <path> agent manifest # Live company-scoped HTTP routes, /json/2/ models & installed x_* cartridge schemas
```
Check `open_agent_notes` in `statera doctor` first — that is the live queue of fixes, ideas, and gripes left by the business owner or previous agents. When you resolve one, mark it resolved via `statera agent notes --resolve <id>` or `POST /api/v3/agent/notes/{id}/resolve`.

## 1.5 Three Documentation Trees (Omarchy Split by Audience)
- **`AGENTS.md` + `.statera/notes/`** — for agents developing Statera's Rust/UI/Lean source code.
- **`skills/statera/` + `skills/statera-make-*/`** — for a business owner's OWN AI agent operating or onboarding raw data (`skills/statera/raw-data-intake.md`) into a live Statera instance (linked automatically into Claude, Codex, Antigravity, Cursor, OpenCode & Pi via `statera agent skills-link`, and embedded in the binary + MCP resources `statera://skills/statera` and `statera://skills/raw-data-intake`).
- **`specifications/`** — Lanyon-style single-source specs compiled deterministically by `python3 scripts/lanyon_synth.py` into both `proof/generated/*.lean` and `crates/statera-core/src/verified_kernels/*.rs` (`--check` enforced in `proof/check.sh` & CI).

## 2. Three-Ring Modularity (Where New Code Belongs)
- **Ring 0 (`core-ledger`, locked Always On):** Auth, Cedar RBAC, SKR03/04 double-entry GL, GoBD Vault, `ML-DSA-65` audit chain. **NEVER** relax a Ring-0 invariant without updating its Lean 4 proof in `proof/` (`0 sorryAx`).
- **Ring 1 (Toggleable First-Party Modules):** `inbox-crm`, `support-desk`, `growth-automation`, `hospitality-pos`, `banquet-events`, `inventory-mrp`, `projects-field`, `team-hr-de`, `compliance-estate`, `agency-multitenant`. Shipped in the single binary, toggled per company via `statera module enable|disable|profile`.
- **Ring 2 (Installable / Removable Mini-Modules & Cartridges):**
  - Business extensions: `cartridges/<slug>/manifest.toml` (`x_*` namespaced models, fuel-metered WASM)
  - German bank drivers: `cartridges/banks/<slug>/bank.toml` (HTTPS-only, IBAN/BLZ auto-detect, GitHub auto-download + `ML-DSA-65`)
  - Service & BYO-AI connectors: `cartridges/services/<slug>/service.toml` (`claude`/`gemini`/`codex` CLI logins, local `Ollama`, BYO API keys in `0600` external vault)

## 3. Hard Floor (Never Optimize Away)
- **File size:** Every `.rs`, `.ts`, `.tsx` file stays `<= 500 LOC`. Split cleanly by domain.
- **Secrets:** Never put API keys, bank PINs, or passwords in SQLite, git, or logs. External secrets live in `0600` vault files outside SQLite.
- **No silent deletes in accounting/POS:** Pre-payment voids go through `void_pos_table_item` (`pos_void_audit` + `ML-DSA-65`); posted moves only reverse via offsetting journal moves.
- **Draft-only AI default:** In-app AI buttons (`POST /api/v3/ai/assist`) run on the user's own CLI login / local Ollama / BYO key and **only produce drafts** — never auto-send external email/WhatsApp or mutate the ledger.
- **Verify before claiming done:** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `node scripts/i18n_check.mjs`, `tsc -b && vite build`, and check the live rendered UI in a real browser.

## 4. Mini-Notes Index (Read Only the One You Need)
- [01-architecture-rings.md](.statera/notes/01-architecture-rings.md) — Crate map & Ring 0/1/2 boundaries
- [02-add-bank-or-service.md](.statera/notes/02-add-bank-or-service.md) — 3-step recipe to add/swap any German bank or service mini-module
- [03-debug-and-fix-playbook.md](.statera/notes/03-debug-and-fix-playbook.md) — Fast triage for POS/TSE, KDS, FinTS/EBICS, and WAL locks
- [04-invariants-and-facts.md](.statera/notes/04-invariants-and-facts.md) — Executable ground-truth checks (`FACTS` discipline)
- [05-agent-safety-envelope.md](.statera/notes/05-agent-safety-envelope.md) — Outbound gates, `AgentGate`, secret vault, and recovery
- [06-problem-solution-ontology-and-reactive-assurance.md](.statera/notes/06-problem-solution-ontology-and-reactive-assurance.md) — First-principles conceptual lens: Problem → Solution ontology, Pareto niches, 3-band assurance gates, and reactive UIs
