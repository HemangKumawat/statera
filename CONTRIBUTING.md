# Contributing to Statera

Thank you for helping build calm, formally verified, local-first software for real organizations.

All contributors are expected to follow our [Code of Conduct](CODE_OF_CONDUCT.md), [AI Policy](AI_POLICY.md), and [Governance Model](GOVERNANCE.md).

---

## Prerequisites

| Tool | Minimum Version | Purpose |
|---|---|---|
| **Rust** | `1.89+` (Edition 2024) | Workspace crates (`statera-core`, `statera-store`, `statera-cli`, cryptography crate) |
| **Node.js** | `22+` | Embedded React 19 + TypeScript UI (`ui/app/`) and repo honesty checks |
| **Formal Proof Toolchain (Optional for UI-only PRs)** | Installed via `elan` (`proof/check.sh`) | Required when touching `specifications/` or `proof/` |
| **Docker / Podman (Optional)** | Latest stable | Testing the rootless `FROM scratch` container build |

---

## Core Engineering Rules (Enforced in CI)

1. **Zero `unsafe` Rust:** The entire workspace enforces `#![forbid(unsafe_code)]` and pedantic Clippy (`-D warnings`).
2. **`<= 500` LOC Per Source File:** Every `.rs`, `.ts`, `.tsx`, `.css`, and `.mjs` file under `crates/`, `ui/app/src/`, and `ui/app/scripts/` must stay at or below 500 lines. Split cohesive modules early instead of growing monolith files.
3. **Strict Honesty & Zero-Leak Gate:** Run `node ui/app/scripts/ui_honesty_check.mjs` before opening a PR. It enforces:
   - Zero competitor names, zero private paths or hostnames, and zero internal implementation jargon in user-facing UI, CLI, docs, and extension manifests.
   - Zero pre-ticked legal/safety consent checkboxes (`useState(false)` default) and zero backend attestation fields defaulting to `true`.
   - Logical CSS properties (`margin-inline`, `padding-inline`, `text-align: start/end`) for full RTL (`AR`) support and accessible labels on every `<button>`, `<select>`, `<input>`, and `<textarea>`.
4. **German Legal Accuracy (`§ 5 UWG`):** Never claim software carries a blanket "GoBD certificate" or guarantees compliance by itself. Always state accurately that Statera is technically engineered to support GoBD-compliant bookkeeping alongside each organization's internal processes.
5. **No Copyleft in the Core Binary:** Statera's compiled Rust binary and embedded UI remain strictly `MIT OR Apache-2.0`. GPL/AGPL tools (such as AqBanking or TailRemote) are integrated strictly as optional external sidecar processes over loopback HTTP or CLI bridges.

---

## Local Verification Commands

Run the full local gate before pushing:

```bash
# 1. i18n, honesty gate, UI tests, typecheck & production bundle
cd ui/app
node ../../scripts/i18n_check.mjs
node scripts/ui_honesty_check.mjs
npm ci --no-audit --no-fund
npm test
npx tsc -b
npm run build
cd ../..

# 2. Enforce <= 500 LOC file limit
find crates ui/app/src ui/app/scripts -type f \
  \( -name '*.rs' -o -name '*.ts' -o -name '*.tsx' -o -name '*.css' -o -name '*.mjs' \) \
  -exec wc -l {} + | awk '$2 != "total" && $1 > 500 { print $1, $2; err=1 } END { exit err }'

# 3. Rust strict Clippy & tests (Core + Enterprise wasm,postgres features)
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --locked --features wasm,postgres -- -D warnings
cargo test --workspace --locked
cargo test -p statera-store -p statera-cli --locked --features wasm,postgres

# 4. Formal verification suite (when modifying specifications/ or proof/)
bash proof/check.sh
```

---

## Authoring Extension Packs & Declarative Workflows

Most vertical-specific functionality belongs in an installable extension pack or a declarative workflow rather than the Core Spine.

### Extension Packs (`cartridges/`)
- Clone the ready-made starter in [`templates/statera-sample-cartridge/`](templates/statera-sample-cartridge/) or scaffold locally with `statera cartridges init <your-slug>`.
- Declare `ring = 2` and namespace all custom models strictly under `x_*` (for example `x_bakery.batch`).
- Follow [`cartridges/REGISTRY-SCHEMA.md`](cartridges/REGISTRY-SCHEMA.md) when submitting a `[[cartridge]]` entry to `cartridges/registry.toml`. Registry PRs are automatically checked by `.github/workflows/cartridge-registry-ci.yml`.

### Declarative Workflows (`cartridges/workflows/*.toml`)
- Keep workflows deterministic, idempotent, and bounded by loop and DSGVO consent guards.
- Test locally with `statera workflow list` and dry-run before opening a PR.

---

## Pull Request Checklist

- [ ] Scope is focused: one bug fix, feature, doc update, or extension addition per PR.
- [ ] New behavior includes unit or integration tests (never mock the core logic under test).
- [ ] `ui_honesty_check.mjs`, `i18n_check.mjs`, `cargo clippy -D warnings`, and `cargo test` all pass.
- [ ] You wrote the PR description in your own words and verified every changed line (see [AI_POLICY.md](AI_POLICY.md)).
- [ ] For breaking changes or new core modules, an RFC was opened first under `docs/plans/` (see [GOVERNANCE.md](GOVERNANCE.md)).

---

## Licensing of Contributions

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Statera is dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT` and `LICENSE-APACHE`), without any additional terms or conditions.
