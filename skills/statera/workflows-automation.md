# Omarchy Custom Workflows, Calm Mail & BYO-AI Connectors

## Omarchy Declarative Workflows (`*.toml`)
- List installed workflows: `statera --db <path> workflow list` or MCP `statera_workflows` (`action: "list"`).
- Load drop-in folder: `statera --db <path> workflow load-dir cartridges/workflows`
- Install from GitHub URL (SSRF-hardened, PQC TLS 1.3): `statera --db <path> workflow install <https://github.com/.../recipe.toml>`
- Always dry-run (`action: "dry_run"`) before enabling a workflow in production; loop bounds and safety caps are proved in `proof/OmarchyWorkflows.lean`.

## Calm Mail & Omnichannel Inbox
- Inspect inbox threads: MCP `statera_list_inbox` or `/api/v3/calm-mail/*`.
- Screener decisions (`Approve` / `Block` / `PaperTrail`) never silently delete messages (`proof/CalmMail.lean`).

## BYO-AI Connectors (Zero Markup)
- In-app AI (`POST /api/v3/ai/assist`) runs on the owner's own `claude`, `gemini`, or `codex` CLI login, local `Ollama`, or external `0600`-vault API key.
- Draft-only by default — never auto-sends external messages.
