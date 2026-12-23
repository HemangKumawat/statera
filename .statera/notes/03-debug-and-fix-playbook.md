# Operator Note 03 — Fast Debug & Fix Playbook

1. **Always start with `statera --db <path> doctor`:**
   - Checks ledger double-entry integrity, tamper-evident audit chain, open `agent_notes`, connected banks, active AI CLI, live operational pulse, and missing GoBD receipts.
2. **POS refuses checkout (`403` in `de_prod`):**
   - Expected behavior! German `KassenSichV` `de_prod` refuses uncertified TSE. Either configure Fiskaly Cloud TSE v2 / Swissbit USB in **Services**, or run staging with `--fiscal-mode dev_sandbox`.
3. **Table stuck occupied or not showing `Frei` on `/book`:**
   - Full checkout (`checkout_pos_table`) always resets `status = 'free'`, `guest_count = 0`, and marks active `pos_table_reservations` as `'completed'`. If guests left without ordering, drop `Guests at table` to `0` on `PosCheckPane`.
4. **Digital Signage doesn't show `AUSVERKAUFT` on 86'd dish:**
   - `public_signage_html` matches `hospitality_menu_items.sold_out = 1` by case-insensitive substring match against signage item names. Confirm dish name matches.
5. **Module toggle refused (`409 Conflict`):**
   - Dependency DAG protection (e.g. `growth-automation` depends on `inbox-crm`). Disable dependents first or pass `cascade: true` / `statera module disable <id> --cascade`.
6. **UI build looks stale inside binary:**
   - `crates/statera-cli/build.rs` embeds `ui/app/dist/`. Always run `cd ui/app && ./node_modules/.bin/tsc -b && ./node_modules/.bin/vite build` BEFORE `cargo build --release`.
