---
name: statera-make-workflow
description: >
  Create, dry-run, and install an Omarchy-style declarative Statera workflow (`*.toml`)
  bounded by `proof/OmarchyWorkflows.lean`. Invoked by `statera agent make workflow`.
---

# Make a Statera Omarchy Workflow (`*.toml`)

1. **Inspect existing recipes first:** Run `statera --db <path> workflow list` and check `cartridges/workflows/*.toml` for reusable templates.
2. **Scaffold cleanly:** Run `statera workflow init <slug>` to generate a valid declarative TOML file with trigger, conditions, loop-bounded actions, and draft-only external comms.
3. **Dry-run before enabling:** Test via MCP `statera_workflows` (`action: "dry_run"`) or `POST /api/v3/omarchy-workflows/{id}/dry-run` and confirm zero unsafe outbound side effects.
4. **Install & verify:** Load with `statera --db <path> workflow load-dir <dir>` and confirm it appears enabled in `statera doctor`.
