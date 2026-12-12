---
name: statera-make-cartridge
description: >
  Create, validate, sign, and upload a brand-new Ring-2 Statera feature cartridge (`manifest.toml`)
  for any industry or niche feature without mutating Ring-0 core tables. Invoked by `statera agent make cartridge`.
---

# Make a Statera Ring-2 Cartridge

Follow these exact steps when a business owner asks for a new custom module or feature pack:

1. **Inspect active context first:** Run `statera --db <path> agent manifest` to confirm no existing vertical or extra pack (`28` built-in packs in `statera cartridges registry`) already covers the request.
2. **Author a strict Ring-2 `manifest.toml`:**
   - `id`: lowercase ASCII `[a-z0-9-]`, `<= 64` chars (e.g. `bakery-sourdough-batches`)
   - `ring = 2` (mandatory — Ring 0/1 mutation is rejected by code & `ExtensionSafety.lean`)
   - `provides_model`: MUST start with `x_` (e.g. `x_bakery.batch`)
   - `fields`: 3–12 clean `[a-z0-9_]` columns tailored to the owner's real workflow (always include `status`)
3. **Install & verify live:**
   - CLI: `statera --db <path> module upload <path/to/manifest.toml>`
   - Or HTTP: `POST /api/v3/modules/cartridges/upload`
   - Verify live CRUD with `GET / POST /api/v3/modules/cartridges/{slug}/records` or MCP `statera_query` / `statera_mutate_custom`.
4. **Never drop columns on non-empty models:** `ExtensionSafety.lean` rejects destructive column drops once records exist; only add new columns.
