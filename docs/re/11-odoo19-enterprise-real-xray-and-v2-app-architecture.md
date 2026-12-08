# Reverse-Engineering Dossier 11 — Clean-Room Odoo 19 Enterprise Live X-Ray & Statera v2 Multi-App Architecture

> **Date:** 2026-12-08 · **Clean-Room Rule:** Structural, schema, navigation, and workflow analysis ONLY. Zero OPL-1 code copied; zero customer PII extracted.  
> **Observed Host:** Live Odoo `19.0` Enterprise (`1,498` addon packages + `/opt/odoo/addons` OCA/EBICS/Sodi custom modules; `222` installed modules, `22` top-level apps).

## 1. Real Production Footprint (How a Multi-Venue Hospitality Group Actually Runs)

Observed structural counts from live multi-company hospitality operations (`4` companies):
- **Chatter / Activity Backbone (`mail.message`):** `9,844` threaded events — the universal glue connecting deals, invoices, bookings, documents, and contacts.
- **Accounting & Banking (`account.move`, `account.journal`, `account.bank.statement.line`):** `2,574` entries across `17` journals (sale, purchase, bank, general) + `309` imported bank statement lines (`EBICS` + `CAMT.053` + `PEPPOL` + `l10n_de_reports` + `DIN 5008`).
- **CRM Pipeline (`crm.lead`, `crm.stage`):** `2,565` opportunities flowing through `6` real stages:
  1. `Anfrage` (seq 10)
  2. `Qualifiziert` (seq 20)
  3. `Besichtigung` (seq 30)
  4. `Angebot` (seq 40)
  5. `Option` (seq 50)
  6. `Gewonnen` (seq 60, `is_won = true`)
- **Contacts (`res.partner`):** `959` unified customer/vendor/venue records.
- **Documents (`documents.document`):** hierarchical workspace (`Inbox`, `Finanzen/{Bank,Einkauf,Verkauf,Steuern,Jahresabschluss,Soziales,Sonstige}`, `Rechtliches/{Verträge,Versicherungen,Darlehen,Anmeldungen}`, `Marketing`, `Employees`, `Projects`, `Sign`) with previewable binary attachments, drag-drop upload, tags, PDF split, and 1-click actions (Create Vendor Bill, Send to Sign).
- **Banquet Occupancy (`sodi.banquet.room` + `sodi.banquet.booking`):**
  - 9 published rooms at Tegeler Seeterrassen (`Palais + Galerie` 1400m²/750 seated, `Kleiner Saal` 350m²/250, `Humboldtsaal` 230m²/160, `Konferenzraum` 135m²/90, `Café` 70m²/60, `Hafenbar` 80 standing, `Pavillon` 200 standing, `Kegelbahn`, `Hochzeitszimmer`) + branch rooms at Neumanns & Neffes.
  - Half-open overlap rule (`occ_from < other.occ_until AND occ_until > other.occ_from`) enforced strictly for `BLOCKING_STATES = ('option', 'bestaetigt')`; `anfrage` and `storniert` never block; adjacent back-to-back events (`14:00–18:00` & `18:00–22:00`) allowed; separate setup/teardown occupancy window vs guest event window.
- **E-Signature (`sign.template`, `sign.request`, `sign.document`):** PDF templates with typed fields, public token signing URLs (`/sign/<token>`), signed PDF archive in Documents.
- **Restaurant POS (`pos_restaurant`, `l10n_de_pos_res_cert`):** Floors, visual tables with seats, courses, split bill, kitchen display, German BSI TSE signed receipts.
- **Planning & HR (`planning.slot`, `planning.role`, `hr.employee`, `hr.attendance`):** Gantt shift scheduling by role & venue, open shifts, check-in/out attendance tracking.
- **Product Catalog (`product.template`, `product.category`):** `93` structured hospitality items across `Eventleistungen / 01 Raummiete .. 08 Pakete`, `Food`, `Services`.

## 2. Merged Unified Architecture (Odoo 19 Enterprise + GoHighLevel 141-MFE X-Ray)

Statera v2 replaces the v1 single-page HTML form with a **real compiled React + TypeScript + Tailwind SPA embedded directly inside the single static Rust binary (`rust-embed`)** backed by comprehensive JSON REST + binary file APIs over the Lean-proved (`150` theorems) post-quantum (`ML-DSA-65`, `X25519MLKEM768`) SQLite core.

### 11 Integrated Workspaces (6 in Simple Owner Mode · 11 in Pro Mode)
1. **Overview** — Executive 3b1b command deck (revenue, pipeline funnel, venue occupancy, unread inbox, unpaid/unmatched bank items, quick actions).
2. **Inbox** — GHL 3-pane omnichannel Conversations + Odoo Discuss (WhatsApp/Email/SMS/FB/IG/Google Reviews, internal notes, Contact 360° sidebar, DSGVO/DND guard).
3. **Pipeline** — Drag-and-drop 6-stage Kanban (`Anfrage → Gewonnen`) + List view + Slide-over Record Sheet with Chatter timeline & 1-click Quote/Booking/Sign conversion.
4. **Banquet & Calendar** — Real horizontal Room Occupancy Gantt timeline + Calendar + List across all venues/rooms with half-open overlap blocking, setup/event times, and human-readable dates.
5. **Documents Vault** — 3-column GoBD workspace: Folder tree + Drag-and-drop real binary PDF/image/text upload + Auto-sorting/Auto-renaming + Inline PDF/image/text previewer + 1-click Create Bill / Send to Sign.
6. **Accounting & Banking** — Multi-tab workbench: P&L/BWA/UStVA Reports + DATEV EXTF & XRechnung 3.0 export, Invoice Builder with DIN 5008 preview & live SEPA GiroCode QR, **Split-screen Bank Reconciliation** (`camt.053` upload + 1-click invoice matching + `pain.001` SEPA batch), Double-Entry Journal Ledger.
7. **Restaurant POS** — Interactive floor plan & table cards, 19%/7% German VAT menu order pad, open checks, split bill, cash/card checkout, BSI TSE signed receipt, Z-report register session, Gift Vouchers (`SKR03 1718`).
8. **Contacts** — Searchable 360° directory with smart segments, DSGVO consent / DND controls, tags, linked history & Chatter.
9. **E-Sign** — Contract templates, PDF upload/generation, signing requests, live public `/sign/:token` signing screen, `ML-DSA-65` tamper-evident seal + auto-archive to `04_Vertraege`.
10. **Marketing & Workflows** — Google Reviews reply desk, visual Trigger → Condition → Action Workflow Builder (live test/toggle/create), First-Party Attribution & True Cash ROAS charts, Trigger Links (`/r/:slug`), CAPI Outbox.
11. **Team & Shifts** — Weekly shift Gantt by employee & role across venues, Check-in/Check-out attendance clock, plus **Trust & API** view (150 Lean proofs, `ML-DSA-65` audit verifier, Cedar RBAC policy tester, Odoo `/json/2/` & MCP status).
