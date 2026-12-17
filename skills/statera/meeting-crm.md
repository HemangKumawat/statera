# Statera Meeting CRM Plugin — Wispr Flow, Call Recorder & MCP Sync Playbook

> Embedded runtime skill (`statera://skills/meeting-crm`).
> Applies when the optional Ring-1 plugin `meeting-crm` is installed for a company.

## 1. Enable the Plugin First
If `meeting-crm` is not yet installed for the active company, enable it cleanly via the App Store UI (`Apps -> Meeting Intelligence & CRM`) or via MCP:
```json
{"tool": "statera_modules", "arguments": {"company_id": 1, "action": "toggle", "id": "meeting-crm", "enabled": true}}
```
All `/api/v3/meetings/*` routes and `statera_meeting_*` MCP tools return `403` / disabled when the plugin is off.

## 2. Syncing Wispr Flow, VTT, SRT, or Local Call Transcripts
Any coding agent (Claude Code, Cursor, Codex, Gemini, Antigravity) can push transcripts directly into Statera with zero cloud SaaS or Supabase:

1. **Locate local notes / transcripts** (e.g. Wispr Flow local SQLite / exports, `.vtt`, `.srt`, `.md`, or `.txt` recordings).
2. **Respect privacy BEFORE ingesting:** If a session is personal, family, medical, or therapy, pass `"is_private": true` and `"tags": ["private"]` (or skip it completely). Statera's Lean-4-proved privacy boundary (`proof/MeetingCrmSafety.lean`) guarantees private meetings NEVER enter Ask-Your-Meetings FTS5, Daily Brief, Weekly Digest, Recap Emails, Warmest Intro Graph, or any `statera_meeting_*` read tool.
3. **Ingest idempotently via `statera_meeting_ingest`:**
   ```json
   {
     "company_id": 1,
     "title": "Garden Hall Banquet Discovery",
     "occurred_at": "2026-12-17T10:00:00Z",
     "external_source": "wispr_flow",
     "external_id": "wf-2026-12-17-01",
     "self_name": "Hemang",
     "transcript": "[00:01] Hemang: ...\n[00:02] Anna Weber: ...",
     "tags": ["banquet", "discovery"]
   }
   ```
   Re-running with the same `(external_source, external_id)` or identical transcript hash is safely deduplicated.

## 3. Available MCP Tools (`meeting-crm` plugin)
- `statera_meeting_overview` — Daily Brief (overdue `i_owe`, waiting `they_owe` > 3d, today's calls, open deals) + Weekly Digest.
- `statera_meeting_ingest` — Idempotent transcript ingest + automatic participants, two-way promises, decisions, scorecard (1-10), and FTS5 indexing.
- `statera_meeting_list` — Search/list non-private meetings with scorecard and open promise counts.
- `statera_meeting_get` — Read one non-private meeting's summary, participants, promises, scorecard, and transcript (capped at 60,000 chars).
- `statera_meeting_promises` — List, add, complete (`done`), snooze (`snoozed` + `snooze_until`), reopen (`open`), or drop two-way promises.
- `statera_meeting_ask` — Grounded SQLite FTS5 search over non-private meeting chunks with clickable `[Meeting #ID]` citations.

## 4. Safety Invariants (`proof/MeetingCrmSafety.lean`)
- **Zero private leakage:** Private meetings are stripped from FTS5 immediately and excluded from every agent tool and brief.
- **Safe Call Recaps:** Review Mode is ON and Client Sending is OFF by default. Recaps respect `crm_contacts.global_dnd` and `email_dnd` and park as non-dispatchable `safe_draft` outbox items unless explicitly unlocked.
