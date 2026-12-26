# Statera Extension Pack Registry Schema (`schema_version = 1`)

Statera's self-hosted App Store reads extension metadata from three git-auditable TOML files:

| File | Role |
|---|---|
| `cartridges/registry.toml` | Canonical index of official and community-submitted extension packs |
| `cartridges/removed.toml` | Gracefully retired or superseded packs (preserves existing data; steers new installs) |
| `cartridges/revoked.toml` | Instant security kill-switch checked by `statera doctor` and installers |

Every pull request modifying these files is automatically checked by `.github/workflows/cartridge-registry-ci.yml`.

---

## 1. Confinement & Trust Model

Extension packs run strictly in the **installable extension layer (`ring = 2`)** and cannot mutate Core Spine accounting tables, posted moves, lock dates, or role policies.

- **Signed Official Registry Packs (`verified_official = true`):** Curated in `HemangKumawat/statera`, accompanied by cryptographic release signatures (`registry.toml.sig` and per-pack `signature.hex`), and verified offline against Statera's embedded release public key.
- **Community Registry Packs (`verified_official = false`):** Submitted via PR to `cartridges/registry.toml` pointing to a public HTTPS repository pinned to an immutable **40-character Git commit SHA** and **SHA-256 digest** of `manifest.toml`. Never point a community registry entry at a moving branch like `main` or `master`.
- **Owner-Explicit Local Trust:** Operators can always install an unsigned local pack on their own host via `statera module upload ./manifest.toml` or the in-app App Store upload dialog after explicit owner confirmation. Local packs remain bound by the exact same `ring = 2`, `x_*` namespace, and capability allowlist checks.

---

## 2. Reserved Namespaces & Naming Rules

| Field | Allowed Pattern | Reserved / Forbidden |
|---|---|---|
| `slug` / `id` | `1..=64` ASCII `[a-z0-9-]` | Must not duplicate an existing registry slug, collide with any built-in workspace module ID, or start with `statera-`, `statera.`, `core-`, or `core.` (reserved for official Statera maintainers). |
| `provides_model` | `x_<namespace>.<entity>` matching `^x_[A-Za-z0-9_.]+$` | Non-`x_*` models (e.g. `account.move`, `res.partner`) are rejected. Community packs cannot shadow official models (`x_ngo.*`, `x_uni.*`, `x_sci.*`, `x_community.*`, `x_hospitality.*`, `x_statera.*`, `x_core.*`). |
| `custom_objects` | Array of `x_*` strings | Same namespace and anti-shadowing rules as `provides_model`. |
| `fields` | `1..=24` items, each `1..=48` ASCII `[a-z0-9_]` | Uppercase, spaces, punctuation, or >24 columns are rejected. |
| `capabilities` | Subset of allowlist below | Any unlisted capability is rejected. |

### Safe Extension Capability Allowlist
1. `read_model_scoped` — Read company-scoped records permitted by the active user's role.
2. `write_custom_field` — Create and update rows inside the pack's own `x_*` custom objects.
3. `emit_signed_webhook` — Emit HMAC-signed outbound `statera.thread/1` webhook events.
4. `read_company_profile` — Read non-secret organization profile metadata (country, chart preset, enabled modules).
5. `ui_panel_render` — Render declarative record lists, forms, and summary cards in the App Store panel.

---

## 3. `manifest.toml` Schema (`schema_version = 1`)

Every extension repository must provide a root `manifest.toml` (see [`templates/statera-sample-cartridge/manifest.toml`](../templates/statera-sample-cartridge/manifest.toml)):

```toml
schema_version = 1
id = "acme-calibration-log"
name = "Lab Calibration & Maintenance Log"
version = "0.1.0"
min_statera_version = "0.16.0"
license = "MIT OR Apache-2.0"
ring = 2
source_suite = "Community"
profile = "university-lab-de"
provides_model = "x_acme_cal.instrument_check"
custom_objects = ["x_acme_cal.instrument_check"]
required_module = "core-ledger"
chart_of_accounts = ["SKR03", "SKR04", "UNI_DRITTMITTEL"]
fields = [
  "instrument_code",
  "calibrated_on",
  "next_due_on",
  "technician",
  "certificate_ref",
  "status",
]
capabilities = [
  "read_model_scoped",
  "write_custom_field",
  "ui_panel_render",
]
summary = "Track periodic equipment calibrations, certificate links, and upcoming due dates."
```

### Field Reference
- `schema_version` *(integer, recommended `1`)*: Manifest schema contract version.
- `id` *(string, required)*: Canonical lowercase slug (`[a-z0-9-]`, max 64 chars).
- `name` *(string, required)*: Human-readable display name.
- `version` *(string, required)*: SemVer version (`MAJOR.MINOR.PATCH`).
- `min_statera_version` *(string, required for community registry)*: Minimum compatible Statera core SemVer (e.g. `"0.16.0"`).
- `license` *(string, required)*: SPDX license expression (OSI-approved; `MIT`, `Apache-2.0`, or `MIT OR Apache-2.0` recommended).
- `ring` *(integer, required)*: Must be literally `2`.
- `provides_model` *(string, required)*: Primary `x_*` custom object model.
- `custom_objects` *(array of strings, optional)*: Additional `x_*` models declared by the pack.
- `fields` *(array of strings, optional, default `["title", "status", "notes"]`)*: Up to 24 typed field keys.
- `capabilities` *(array of strings, required)*: Explicit subset of the 5 allowed capabilities above.
- `summary` *(string, required)*: One concise plain-English sentence (<= 220 chars).

---

## 4. `versions.toml` Compatibility Matrix

Community extension repositories should ship a sibling `versions.toml` mapping each release to its minimum/maximum tested Statera version, immutable Git commit SHA, and `manifest.toml` SHA-256 checksum:

```toml
schema_version = 1
slug = "acme-calibration-log"

[[release]]
version = "0.1.0"
released_at = "2026-12-26"
min_statera_version = "0.16.0"
max_statera_version = "0.x"
commit_sha = "0123456789abcdef0123456789abcdef01234567"
manifest_sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
changelog = "Initial release with calibration schedule fields and reminder workflow."
```

---

## 5. Community `[[cartridge]]` Entry in `cartridges/registry.toml`

To publish your pack in the Community Registry, open a PR appending one `[[cartridge]]` block to `cartridges/registry.toml`:

```toml
[[cartridge]]
slug = "acme-calibration-log"
name = "Lab Calibration & Maintenance Log"
source_suite = "Community"
category = "Science & Research Labs"
profile = "university-lab-de"
provides_model = "x_acme_cal.instrument_check"
required_module = "core-ledger"
chart = "UNI_DRITTMITTEL"
license = "MIT OR Apache-2.0"
min_statera_version = "0.16.0"
verified_official = false
commit_sha = "0123456789abcdef0123456789abcdef01234567"
manifest_sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
manifest_url = "https://raw.githubusercontent.com/your-org/statera-acme-calibration-log/0123456789abcdef0123456789abcdef01234567/manifest.toml"
versions_url = "https://raw.githubusercontent.com/your-org/statera-acme-calibration-log/0123456789abcdef0123456789abcdef01234567/versions.toml"
fields = ["instrument_code", "calibrated_on", "next_due_on", "technician", "certificate_ref", "status"]
summary = "Track periodic equipment calibrations, certificate links, and upcoming due dates."
```

### Registry CI Rules Checked Automatically
1. Valid TOML in `cartridges/registry.toml`, `cartridges/removed.toml`, `cartridges/revoked.toml`, and all bundled manifests.
2. Zero duplicate `slug` values across `registry.toml`.
3. Zero symlinks anywhere inside `cartridges/` or `templates/statera-sample-cartridge/`.
4. Strict `x_*` model confinement and no shadowing of official models or reserved `statera.*`/`core.*` namespaces.
5. Every community entry (`verified_official = false`) must use HTTPS, pin a 40-char `commit_sha` inside `manifest_url`, provide a 64-char hex `manifest_sha256`, and declare `min_statera_version`.
6. No active entry may match an open blanket revocation in `cartridges/revoked.toml`.
