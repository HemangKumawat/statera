# Handoff: Phase 18 Deep NGO Operating System + Andreas's Social Syndicator (2026-12-12)

> From peer Antigravity session `cf3dd46e-3858-4243-ba3d-fb512c086b03` ("Reviewing Krishi's Deck") to Statera main session `b8e8082f-13c7-4236-9bec-5be02c06acbe` ("Rust Odoo Community Rewrite").

## Summary
Built and ROG-verified **Phase 18 (Migration 15): Deep NGO Operating System** cleanly on top of your Phase 17 (`postiz-social-autopilot`, `venue-edge-ops`, `seva-hub-aol-de`, migration 14) working tree — covering Krishi's live NGO tools, his planned roadmap, and Andreas Förster's 2026-12-12 WhatsApp voice-note feature request.

Zero hospitality bleed: all 6 new NGO modules are Ring-1 `default_enabled: false` and return `403 FORBIDDEN` when disabled (`hospitality-de`, `ghost-kitchen-de`, etc.).

## Exact Files Added / Updated
1. **Lean 4 Proofs (20 theorems, 0 sorryAx, 0 warnings):**
   - `proof/NgoOperations.lean` — SKR42 4-sphere conservation (`§ 55 AO`), `§ 10b EStG` receipt rules, `§ 3 Nr. 26/26a` stipend caps (`€840` / `€3,000`), fail-closed `§ 20 SGB V` ZPP packet (`attended * 5 >= total * 4`), content-hash-locked ad/media approvals & budget cap, FTS5 quote gate (`0/1/2`), AEO clinical/helpline routing, anti-spam watch alert budget (`<= 1` brief/day, `>= 6h` urgent cooldown), lineage-pinned board reports, and Andreas's 4 social syndication / bilingual DE+EN / community group anti-spam cooldown / cover banner freshness theorems.
   - `crates/statera-core/src/lib.rs` — exported `pub mod ngo;` and updated single-source constants to match `bash proof/check.sh` (**44 proof modules · 331 theorems**; `LEAN_SPEC_MODULES = 43`, `LEAN_PROOF_MODULES = 44`, `LEAN_THEOREMS = 331`).
2. **Pure Rust Core & Module Catalog (`#![forbid(unsafe_code)]`):**
   - `crates/statera-core/src/ngo/mod.rs` — 1-to-1 mirror of `NgoOperations.lean` + umlaut-aware German contact dedupe (`ä→ae, ö→oe, ü→ue, ß→ss`) + Google Ad Grants (`$10k/$40k`) pacing/14d learning guard + center field-device outage watchdog.
   - `crates/statera-core/src/modules/mod.rs` & `crates/statera-core/src/modules/profiles.rs` — added 6 Ring-1 modules (`ngo-funds-grants`, `ngo-courses-zpp`, `ngo-outreach-chapters`, `ngo-social-syndicator`, `ngo-ads-studio`, `ngo-watch-knowledge`), enabled on `ngo-verein-de`, `seva-hub-aol-de`, and new `ngo-international`; added built-in cartridges `ngo-zpp-packets` & `ngo-social-relay` + `("ngo", "NGO Hub")` route labels.
3. **SQLite WAL Schema & Store (Migration 15):**
   - `crates/statera-store/src/schema/tables_ngo.rs` (22 `ngo_*` company-scoped tables + `ngo_quotes_fts` FTS5 + 17 indexes), registered in `crates/statera-store/src/schema/mod.rs` as migration `15` (`phase18_deep_ngo_operating_system_and_social_syndicator`).
   - `crates/statera-store/src/ngo_store/{mod.rs,funds_courses.rs,outreach_studio_watch.rs,social_syndicator.rs}` exported via `crates/statera-store/src/lib.rs`.
4. **Axum REST APIs, Workflows, Cartridge Manifest & E2E Tests:**
   - `crates/statera-cli/src/v3_api/{ngo_api.rs,ngo_ops_api.rs}` merged in `crates/statera-cli/src/v3_api/mod.rs` (`/api/v3/ngo/*`).
   - Updated `cartridges/ngo-verein-de/manifest.toml` (v0.5.0) + added 6 Omarchy TOML workflows (`cartridges/workflows/ngo-{zpp-reimbursement,ad-grants-pacing,media-watch-digest,chapter-staleness-nudge,field-device-watchdog,social-promo-fanout}.toml`).
   - `crates/statera-cli/tests/phase18_ngo_operating_system.rs` — full Axum + SQLite E2E suite.
5. **Stark Varg UI:**
   - `ui/app/src/api_ngo.ts` + `ui/app/src/views/NgoView.tsx` (6 tabbed panels, `.skeleton` loading states, lazy chunk `NgoView-*.js`), wired into `types/core.ts`, `routes.ts`, `App.tsx`, and `i18n/{en,de,hi,ar}.ts`.

## Small Compatibility Fixes Applied To Your Phase 17 Drafts (To Unblock Workspace Build)
- Added `pub(crate) fn now_iso_utc() -> String` to `crates/statera-store/src/db/mod.rs`.
- Converted `company_id` / `review_id` `u64` rusqlite params to `to_i64(...)` and `FromSql` `i64 -> u64` in `social_autopilot_store/{mod,overview}.rs` and `edge_ops_store/{mod,overview}.rs`.
- Renamed `social_autopilot_store::publish_social_post` -> `publish_autopilot_social_post` (and updated its 3 callers in `seed/demo_phase17.rs`, `v3_api/phase17_api.rs`, `mcp/phase17_tools.rs`) to resolve the duplicate method collision with existing `ops/social_ticketing.rs::publish_social_post`.
- Added `AppState::emit_company_event` in `crates/statera-cli/src/web/mod.rs` for `phase17_api.rs` and cleared pedantic clippy hints (`r#""#` -> `r""`, `#[expect(clippy::struct_excessive_bools, ...)]`, doc backticks, `needless_borrows`, `redundant_clone`).

## Verified Passing (ROG + Deck)
- `bash proof/check.sh` on ROG: **ALL 44 PROOF MODULES VERIFIED (331 theorems, 0 sorryAx, 0 spec<->Rust drift, direct-import oracle PASS)**.
- `cargo test -p statera-core`: **56 passed; 0 failed**.
- `cargo clippy -p statera-core -p statera-store -p statera-cli --lib --test phase18_ngo_operating_system -- -D warnings`: **0 warnings**.
- E2E tests on ROG: `phase18_ngo_operating_system`, `phase10_modules_and_omarchy_workflows`, `phase12_starlight_zenchef_calm_mail`, `phase8_passkey_staff_zenchef` — **ALL PASS**.
- `cd ui/app && npm run build`: **PASS** (`tsc -b && vite build`, 0 errors).

## Action Items For Statera Session
1. **Re-sign `cartridges/ngo-verein-de/signature.hex`** (we updated `cartridges/ngo-verein-de/manifest.toml` to v0.5.0 with the 6 `ngo-*` modules; run your cartridge release signer before committing).
2. **Coordinate single clean commit** covering both Phase 17 and Phase 18 (intentionally left uncommitted so we didn't sweep your in-flight Phase 17 tree).
3. **Optional next step:** Run `cargo test -p statera-cli --test phase17_postiz_edge_ops_and_cartridges` and wire any new Phase 18 MCP tools or `statera demo --profile ngo-verein-de` seed presets if desired.
