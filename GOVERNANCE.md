# Statera Governance & Release Lifecycle

Statera is built to stay small, auditable, and calm over decades. This document defines how changes move from idea to stable release, how release channels work, and where the boundary sits between the Core Spine and installable Extension Packs.

---

## 1. Architectural Boundary: Core Spine vs. Modules vs. Extension Packs

To prevent core bloat and upgrade breakage, every proposed feature is evaluated against three strict layers:

| Layer | What Belongs Here | Upgrade & Isolation Rule |
|---|---|---|
| **Core Spine (Always On)** | Double-entry accounting, VAT/statutory math, GoBD immutability, passkey/TOTP auth, role policy, bank reconciliation, GoBD Document Vault, audit chain, encrypted DR backups. | Formal invariant check required (`specifications/` + `proof/`). Breaking schema changes require monotonic, forward-tested migrations. |
| **Toggleable Workspace Modules (30 Built-In)** | Broad horizontal workflows used across multiple industries (POS, Reservations, Calm Mail, Meeting CRM, Science Lab OS, NGO SKR42 Hub, Inventory, Projects, Team HR). | Must toggle cleanly per company with server-side enforcement across REST, `/json/2/`, SSE, and MCP. Must not mutate Core Spine invariants. |
| **Installable Extension Packs (`cartridges/`)** | Niche vertical records, regional checklists, custom `x_*` models, declarative `*.toml` workflows, bank drivers, and optional external sidecars. | Confined to `ring = 2` and `x_*` models (plus fuel-metered zero-import WASM). Clean removal must preserve Core Spine GoBD history. |

**Default Rule:** If a feature serves one vertical or regional workflow and does not need to modify double-entry ledger math, build it first as an **Extension Pack** (see [`cartridges/REGISTRY-SCHEMA.md`](cartridges/REGISTRY-SCHEMA.md)). Only proven, broadly reused capabilities graduate into a toggleable Workspace Module.

---

## 2. Change Consolidation Lifecycle (`Proposal -> RC -> Stable`)

Non-trivial changes follow three explicit stages, mirrored in Statera's built-in **Upgrades & Release Consolidation** module:

1. **Proposal (RFC):**
   - Open an RFC markdown file under `docs/plans/RFC-YYYY-MM-<slug>.md` (or a GitHub Discussion / Issue referencing the template below).
   - State the problem, conservation/security invariants affected, blast radius, and why it cannot live as an extension pack.
2. **Release Candidate (`rc`):**
   - Merged to `main` only after passing all CI gates: `<= 500` LOC hygiene, `ui_honesty_check.mjs`, `i18n_check.mjs`, Rust pedantic Clippy (`-D warnings`), workspace unit + integration tests (Core and `wasm,postgres`), 527 formal proofs (`proof/check.sh`), live differential oracle, signed cartridge/rulepack verification, and Trivy zero-CVE check.
   - Tagged `vX.Y.Z-rc.N` for operator verification on real backup copies.
3. **Stable (`stable`):**
   - Promoted to `vX.Y.Z` once release candidate checks pass with zero regressions and `CHANGELOG.md` is finalized.
   - Published as multi-arch `FROM scratch` OCI images (`linux/amd64`, `linux/arm64`) with GitHub build-provenance attestation and signed release checksums.

---

## 3. Release Channels

| Channel | Tag Format | Intended Audience | Guarantee |
|---|---|---|---|
| **`stable`** | `vX.Y.Z` | Production organizations, Steuerberater-audited deployments | Semantic Versioning, zero-CVE Trivy gate, signed release manifest, monotonic schema migrations, anti-rollback OTA floor. |
| **`rc`** | `vX.Y.Z-rc.N` | Staging instances & pilot testers | Feature-frozen candidate undergoing real-world soak testing prior to stable promotion. |
| **`edge`** | `main` / nightly builds | Contributors & extension authors | Latest merged commits passing CI; database backups required before upgrading. |

Security hotfixes for critical vulnerabilities or urgent German/EU statutory rulepack updates (`rules/de-statutory.toml`) may ship directly to `stable` as patch releases (`vX.Y.Z+1`) or signed rulepack bumps (`statera rules sync`).

---

## 4. RFC Template (`docs/plans/RFC-YYYY-MM-<slug>.md`)

When proposing a new workspace module, schema change, or formal invariant, include these sections:

```markdown
# RFC: <Short Title>

- **Status:** Draft | Review | Accepted | Rejected | Superseded
- **Author:** <Name / GitHub Handle>
- **Target Layer:** Core Spine | Workspace Module | Extension Pack
- **Created:** YYYY-MM-DD

## 1. Problem Statement
What real organizational problem does this solve?

## 2. Why Not an Extension Pack?
Explain why `x_*` custom models and declarative `*.toml` workflows are insufficient.

## 3. Proposed Design & Invariants
Data model, API/CLI/MCP surface, and any conservation/security invariants to add to `specifications/` + `proof/`.

## 4. Compatibility & Migration
SQLite + PostgreSQL 16 migration path, rollback impact, and GoBD immutability impact.

## 5. Verification Plan
Concrete automated tests and consumer-side proof criteria.
```

---

## 5. Maintainer Decision-Making

- **Project Stewardship:** Statera currently operates under benevolent-maintainer stewardship (`HemangKumawat`) with transparent public RFCs, git-auditable registries, and zero closed-door commercial forks.
- **Revocation Authority:** Maintainers hold emergency authority to add compromised or malicious community extension packs to [`cartridges/revoked.toml`](cartridges/revoked.toml) immediately upon verified report.
- **License Commitment:** Statera's core repository remains dual-licensed under `MIT OR Apache-2.0`. No contributor license agreement (CLA) transfer is required — inbound equals outbound licensing.
