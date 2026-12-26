# Statera Sample Extension Pack

A ready-to-clone starter template for publishing community Statera extension packs (`ring = 2`).

## Quick Start

1. Copy this directory into your own public Git repository (for example `your-org/statera-your-pack`).
2. Edit `manifest.toml`:
   - Pick a unique lowercase `id` (`[a-z0-9-]`, never starting with `statera-` or `core-`).
   - Rename `provides_model` and `custom_objects` to your own `x_<your_namespace>.<record>` model.
   - Define up to 24 snake_case `fields` and keep `capabilities` strictly minimal.
3. Test locally against your Statera instance:
   ```bash
   statera --db ./dev.db module upload ./manifest.toml
   statera --db ./dev.db doctor
   ```
4. Tag a release and update `versions.toml` with the exact 40-char Git commit SHA and `sha256sum manifest.toml` digest.
5. Open a PR to [`HemangKumawat/statera`](https://github.com/HemangKumawat/statera) adding your pinned `[[cartridge]]` block to `cartridges/registry.toml` following [`cartridges/REGISTRY-SCHEMA.md`](../../cartridges/REGISTRY-SCHEMA.md).

## Included Files

- `manifest.toml` — Declarative `ring = 2` extension manifest validated by Statera and registry CI.
- `versions.toml` — Compatibility matrix pinning Statera core versions, commit SHAs, and manifest digests.
- `AGENTS.md` — Concise AI-assistant instructions so contributors and coding agents stay inside `x_*` confinement rules.
- `.github/workflows/validate-and-release.yml` — SHA-pinned GitHub Actions workflow validating TOML syntax, namespace confinement, and zero symlinks on every push/PR.
- `LICENSE` — MIT license text (change to `MIT OR Apache-2.0` or another OSI license if preferred).
