---
name: statera
description: >
  REQUIRED for operating, configuring, automating, or troubleshooting a live Statera ERP/CRM/Hospitality
  instance via CLI (`statera`), MCP (`statera mcp` / `POST /api/v3/mcp`), or `/json/2/`.
  Triggers: accounting, SKR03/SKR04/SKR42, Steuerberater pack, DATEV, ELSTER, GoBD, FinTS/AqBanking,
  restaurant POS, KDS, Auto-86, Storno voids, Zenchef reservations, Lieferando/Wolt/Uber Eats delivery,
  banquet Gantt, Calm Mail, Ring-1 module toggles, vertical profiles (NGO, University, Hospitality, Agency),
  Ring-2 extra cartridges (Odoo/StarLight/GHL/Zenchef), `.toml` upload, Omarchy custom workflows, and
  `statera doctor` triage. For developing Statera's Rust/Lean source code, read repository `AGENTS.md` instead.
---

# Statera Operations Skill (DHH × Omarchy AI-Native Runtime)

Operate any live [Statera](https://github.com/HemangKumawat/statera) instance through deterministic CLI,
MCP, and `/json/2/` surfaces — never guess flags, never touch Ring-0 invariants, and never auto-send
external money or messages without explicit human approval.

## First 10 Seconds — Sense Before Acting

```bash
statera --db <path> doctor                  # Live ground truth: ledger, modules, cartridges, banks, ops pulse, open agent_notes
statera --db <path> agent manifest          # Company-filtered JSON map of EVERY enabled route, model & x_* cartridge schema
statera commands --json                     # Complete self-describing CLI command table (summary, args, examples, safety class)
```

Over HTTP / Tailscale (when connecting to a running Statera server):
- `GET /llms.txt` — compact public discovery pointer
- `GET /api/v1/agent/manifest.json` — live company-scoped routes, models, installed `x_*` schemas & AgentGate ceilings
- `POST /api/v3/mcp` — JSON-RPC 2.0 MCP endpoint (42 tools + 6 resources, including `statera_doc_ingest`, `statera_intake`, `statera_email_ingest_batch`, `statera_blackbox_reports`, `statera_adaptive_surface`, `statera_sentiment`, `statera_web_presence`, `statera_social_autopilot`, `statera_edge_ops`, `statera_edge_tuning`, `statera_science_lab`, `statera_staff_diagnostics`, and `statera_ota_manager` for IWinter `ML-DSA-65` OTA patches, Canary rings & A/B rollback)
- `statera://skills/raw-data-intake` — MCP resource with the complete LLM onboarding protocol for sorting raw business files, emails, invoices, menus & leases into Statera
- `statera ota sign-manifest|verify-manifest|export-runner` — sign/verify PQC OTA manifests (`SigDomain::OtaRelease`) and export atomic A/B binary updater + digest-pinned Podman Quadlet units
- `GET /api/v3/sync/status` — live multi-computer LAN/Tailscale URLs, connected peer devices (RAM), and installable PWA status (`/manifest.webmanifest`)

## Topic Guides (Read Only What Matches the Task)

- [`raw-data-intake.md`](raw-data-intake.md) — **READ FIRST when onboarding a real business:** sorting messy folders, PDFs/OCR scans, Gmail/IONOS IMAP mailboxes, menus, leases, contracts & WhatsApp/email exports into Statera cleanly by legal entity with confidence review
- [`accounting-tax.md`](accounting-tax.md) — SKR03/04/42/Drittmittel switcher, 1-click Steuerberater Sign-Off Pack, DATEV/ELSTER/GoBD, FinTS/AqBanking, `statera_post_move` step-up
- [`hospitality-pos.md`](hospitality-pos.md) — POS tables, seat ordering, KDS, Auto-86, GoBD Storno voids, Zenchef reservations/waitlist, Lieferando/Wolt/Uber delivery, Banquet Gantt & Quotes
- [`modules-cartridges.md`](modules-cartridges.md) — Ring-0/1 toggles (25 modules incl. `postiz-social-autopilot`, `venue-edge-ops`, `science-lab-ops`, and 6 NGO/SevaHub/Krishi modules), 14 one-click org profiles (Hospitality, NGO, SevaHub, University, Agency, etc.), 50 signed packs (`8` verticals + `20` Odoo/StarLight/GHL/Zenchef extras + `14` SevaHub/AoL & Krishi Deck packs + `8` Science/Campus packs), `.toml` upload/export & live `x_*` CRUD
- [`workflows-automation.md`](workflows-automation.md) — Omarchy `*.toml` workflows, dry-run sandbox, GitHub URL install, Calm Mail screening, BYO-AI CLI/Ollama setup
- [`troubleshoot-and-verify.md`](troubleshoot-and-verify.md) — `statera doctor`, `statera verify`, `agent_notes` queue, Lanyon verified specs, and headless `statera agent look` UI verification

Creating new extensions has dedicated skills: `statera-make-cartridge` and `statera-make-workflow`.

## Critical Safety Floor (Hard Gates Enforced in Code & Lean 4)

1. **Never bypass Ring-0 invariants:** Posted ledger moves are immutable (reverse via offsetting move only); POS voids go through `void_pos_table_item` (`pos_void_audit` + `ML-DSA-65`).
2. **Simulate before commit:** Always call `statera_post_move` with `simulate_only: true` first. Live commits above `max_auto_commit_minor` require a real server-minted `stepup_token` (`AgentGate.lean`).
3. **Draft-only external comms:** AI drafts (`POST /api/v3/ai/assist`) and Steuerberater kits NEVER auto-send email/WhatsApp or bank transfers (`pain.001`) without explicit owner confirmation.
4. **Ring-2 confinement:** Custom modules and records live strictly in `ring = 2` under `x_*` namespaces; never mutate Ring-0 core tables or store secrets in SQLite (external `0600` vault only).
5. **Close the loop:** When resolving an item from `open_agent_notes`, mark it resolved via `statera agent notes --resolve <id>` or MCP `statera_notes`.
