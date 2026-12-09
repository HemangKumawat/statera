# Mini-Note 05 — Agent Safety Envelope & Self-Healing Loop

1. **Draft-Only AI Default:**
   - Every in-app AI button (`POST /api/v3/ai/assist`) runs on the user's own signed-in CLI (`claude`, `gemini`, `codex`), local `Ollama`, or BYO API key.
   - AI output ONLY populates draft text boxes or owner briefings. It **never** calls `POST /api/v2/inbox/reply`, `POST /api/v2/sepa/batches`, or `post_journal_move` autonomously.
2. **External Secret Separation:**
   - Connector API keys live in `<vault_dir>/connector_secrets.json` (`chmod 0600`), never in SQLite tables, never echoed in GET responses, and never committed to git.
3. **Supply-Chain Verification for GitHub Mini-Modules:**
   - Downloaded `bank.toml` and `service.toml` manifests MUST use `https://` endpoints (localhost allowed strictly for local `Ollama`/`OpenWA`), pass strict slug/binary validation, and verify `ML-DSA-65` `.sig` whenever published.
4. **The Owner ↔ Agent Repair Loop (`agent_notes` + `ink.js`):**
   - Business owners jot issues or feature tweaks right inside **Modules → AI, Services & Agent Notes** (or sketch over any screen with `ink.js`).
   - Coding agents run `statera doctor`, pick up `open_agent_notes`, apply minimal verified fixes, and mark each note resolved with its commit hash.
