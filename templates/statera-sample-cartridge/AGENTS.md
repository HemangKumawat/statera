# AGENTS.md — Statera Extension Pack Rules

When editing this Statera extension pack:

1. **Stay strictly confined to `ring = 2`:** Never change `ring` away from `2` and never declare capabilities outside the 5-item allowlist (`read_model_scoped`, `write_custom_field`, `emit_signed_webhook`, `read_company_profile`, `ui_panel_render`).
2. **Namespace all models under `x_*`:** Every entry in `provides_model` and `custom_objects` must start with `x_` and use only `[A-Za-z0-9_.]`. Never shadow built-in or official models (`x_ngo.*`, `x_uni.*`, `x_sci.*`, `x_community.*`, `x_hospitality.*`).
3. **Keep fields clean:** Maximum 24 items in `fields`, each 1..=48 ASCII `[a-z0-9_]` characters.
4. **Pin releases immutably:** Before opening a PR to `HemangKumawat/statera`'s `cartridges/registry.toml`, compute `sha256sum manifest.toml`, pin the exact 40-character Git commit SHA in `versions.toml` and `manifest_url`, and never point to a moving branch (`main`/`master`).
5. **No secrets, no symlinks, no competitor names:** Keep all text vendor-neutral, plain English/German, and free of credentials or local filesystem paths.
