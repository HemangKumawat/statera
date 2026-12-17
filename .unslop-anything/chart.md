# Chart

Stack: React 19 + TypeScript 5 + Vite 6 (embedded in Rust Axum binary `statera`)
Platforms: web (desktop 1280–3440px, tablet 768px, mobile 375px)
Visits: on

## Top tasks
1. Triage incoming guest/vendor emails and save local drafts or send replies (`InboxView`)
2. Review incoming PDFs/receipts in the Smart Intake Queue and archive GoBD documents (`DocumentsView`)
3. Check daily cash, open bookings, and operational alerts at a glance (`OverviewView`)
4. Install or remove business modules from the built-in App Store (`AppStoreView`)

## Users and context
Hospitality and SMB owners, managers, and floor staff working at a back-office desk, on a tablet on the floor, or quickly checking on a phone between services. Needs calm visual rhythm, clear pre-click gates (Safe Draft vs Live Send), high contrast in both light and dark modes, and full keyboard/touch ergonomics.

## Brand
- Color: Warm Alabaster `#f6f4ef` + Botanical Deep Pine `#2b6452` (Chalk light); Warm Charcoal `#131210` + Luminous Eucalyptus `#63b597` with `#2d7a60` solid fills (Obsidian dark); Indigo `#4a5da6`/`#4b5fae` strictly reserved for local-only Safe Drafts
- Type: Platform-native humanist sans stack (`-apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Segoe UI', system-ui`) + JetBrains Mono / system monospace for tabular amounts and IDs
- Keep: Ambient Lifeline pill in topbar for peripheral live-sync/mailbox/intake visibility; QuickDock thin-slice ribbon for owner's most-used views
- Style: none (custom Organic Calm brand system)

## Accepted
- `default-lucide`: Global house icon stroke (`stroke-width: 1.75`) is set on `.lucide` in `ui/app/src/styles/tokens.css`, per `detect.js --list-rules` guidance (2026-12-17).
- `status-dot` / `decorative-pulse` (inline on `.lifeline-dot`, `.sync-dot`, `.blackbox-pulse`): Each 7px indicator represents a live network/sync/recording status paired with an explicit text label; pulse animation runs only while actively syncing or recording (2026-12-17).

## Off limits
- Business logic, API contracts, GoBD/Lean 4 ledger invariants, and existing route URLs
