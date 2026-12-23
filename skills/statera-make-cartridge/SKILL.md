---
name: statera-make-cartridge
description: >
  Create, validate, sign, and upload a brand-new Statera extension cartridge (`manifest.toml`)
  for any industry or niche feature without mutating core ledger tables. Invoked by `statera agent make cartridge`.
---

# Make a Statera Extension Cartridge

Follow these exact steps when a business owner asks for a new custom module or feature pack:

1. **Inspect active context first:** Run `statera --db <path> agent manifest` to confirm no existing vertical or extra pack (`50` built-in packs in `statera cartridges registry`) already covers the request.
2. **Author a sandboxed extension `manifest.toml`:**
   - `id`: lowercase ASCII `[a-z0-9-]`, `<= 64` chars (e.g. `bakery-sourdough-batches`)
   - `ring = 2` (mandatory — core ledger mutation is rejected by the extension safety guard)
   - `provides_model`: MUST start with `x_` (e.g. `x_bakery.batch`)
   - `fields`: 3–12 clean `[a-z0-9_]` columns tailored to the owner's real workflow (always include `status`)
3. **Install & verify live:**
   - CLI: `statera --db <path> module upload <path/to/manifest.toml>`
   - Or HTTP: `POST /api/v3/modules/cartridges/upload`
   - Verify live CRUD with `GET / POST /api/v3/modules/cartridges/{slug}/records` or MCP `statera_query` / `statera_mutate_custom`.
4. **Never drop columns on non-empty models:** the extension safety guard rejects destructive column drops once records exist; only add new columns.
