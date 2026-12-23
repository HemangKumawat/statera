# Statera (`v0.12.0`) — Codebase & Modules Map

> Generated deterministically from the Statera `v0.12.0` workspace. Every source file `<= 500` LOC.

## 1. Workspace Overview

| Layer | Path | Files | Total LOC | Purpose |
|---|---|---:|---:|---|
| `statera-core` | `crates/statera-core/src/` | 73 | 21,065 | Pure domain math, role access policy, German tax/VAT/hospitality rules, module catalog, spec-synthesized verified kernels, zero I/O |
| Crypto Library | `crates/` crypto library | 7 | 2,331 | Modern cryptography: FIPS 204 signatures, hybrid vault sealing, mandatory TLS 1.3 transport, WebAuthn/Argon2id/TOTP, 0600 secret I/O |
| `statera-store` | `crates/statera-store/src/` | 216 | 72,431 | SQLite WAL ledger (schema v31), GoBD triggers, EN 16931/XRechnung/PEPPOL/DATEV/ELSTER/DSFinV-K/TSE, HGB § 290/§ 311, all domain stores |
| `statera-cli` | `crates/statera-cli/src/` | 138 | 49,573 | Single-binary Axum HTTP/SSE server, MCP JSON-RPC (82 tools + resources), CLI subcommands, TLS egress/SSRF guard, live banking/TSE/IMAP/SMTP |
| Integration tests | `crates/statera-cli/tests/` | 42 | 13,489 | End-to-end HTTP, MCP, fiscal, crypto, DR, and Pass 31 regression suites |
| React 19 + Vite UI | `ui/app/src/` | 164 | 46,588 | Embedded SPA (EN/DE/HI/AR RTL, organic UI, passkey-only, zero-slop verified) |
| Formal Proofs | `proof/` | 60 | 10,415 | 55 proof modules, 527 machine-checked theorems, 0 unproven axioms |
| Extension Packs & Workflows | `cartridges/` + `workflows/` | 199 | — | Signed installable domain packs (`x_*` namespace) & declarative workflows |

## 2. Modular Architecture (Core · Official Modules · Extension Packs & Profiles)

### Official Workspace Modules (`crates/statera-core/src/modules/mod.rs`)

| Module ID | Display Name | Category | Default |
|---|---|---|---|
| `core-ledger` | Core Ledger, Auth & GoBD Vault | `Core Spine` | true |
| `inbox-crm` | Omnichannel Inbox, Deals & E-Sign | `Sales & Comms` | true |
| `support-desk` | AI Support Desk, Widget & Portal | `Sales & Comms` | false |
| `meeting-crm` | Meeting Intelligence & Promise CRM | `Sales & Comms` | false |
| `growth-automation` | Growth Workflows, Campaigns & AI KB | `Marketing & Agency` | false |
| `hospitality-pos` | Restaurant POS, Floor Plan & KDS | `Hospitality & Retail` | false |
| `reservations-host` | Table Reservations & Host Desk | `Hospitality & Retail` | false |
| `delivery-aggregators` | Delivery Apps (Lieferando · Wolt · Uber · Direct €0) | `Hospitality & Retail` | false |
| `omarchy-workflows` | Custom Workflows & Automation Recipes (*.toml) | `Extensibility & Automation` | false |
| `voice-blackbox` | Voice Feedback & RAM Diagnostic Recorder (60s + ±1h) | `Extensibility & Automation` | false |
| `reputation-reach` | Sentiment Radar & Consolidated Web Presence Reach | `Marketing & Agency` | false |
| `social-autopilot` | Social Autopilot & Comment Sentiment Sync | `Marketing & Agency` | false |
| `venue-edge-ops` | Edge Ops: CCTV, Wi-Fi, Remote Desk (4K 240Hz HDR10) & IP-KVM | `Infrastructure & Edge Ops` | false |
| `science-lab-ops` | Science & University Research Lab OS (ELN · LIMS · FAIR Auto-Sort) | `Science & Research Labs` | false |
| `banquet-events` | Banquet Halls, Signage & 0%-Fee Tickets | `Hospitality & Events` | false |
| `inventory-mrp` | Inventory, FIFO/AVCO & Recipes | `Supply & Production` | false |
| `projects-field` | Projects, Field Service & Helpdesk SLA | `Delivery & Trades` | false |
| `team-hr-de` | Team Shifts, ArbZG Timeclock & LODAS | `HR & German Payroll` | false |
| `compliance-estate` | Compliance Radar (L1–L14) & Leases | `Governance & Legal` | false |
| `agency-multitenant` | Agency Sub-Accounts & Signed Snapshots | `Marketing & Agency` | false |
| `ngo-funds-grants` | NGO Funds (SKR42), § 10b Receipts, Grants & Stipends | `NGO & Nonprofit` | false |
| `ngo-courses-zpp` | NGO Courses, ZPP § 20 SGB V Packets & USC Check-Ins | `NGO & Nonprofit` | false |
| `ngo-outreach-chapters` | NGO Chapters, Volunteers & Outreach CRM | `NGO & Nonprofit` | false |
| `ngo-social-syndicator` | Event Broadcast, Channel Pings, Group Relay & Banner Guard | `Growth & Cross-Industry` | false |
| `ngo-ads-studio` | Google/Meta Ads Pacing, 14d Learning Guard & Hash-Locked Media Gate | `Growth & Cross-Industry` | false |
| `ngo-watch-knowledge` | Verified Quote Gate, AEO Safety, Anti-Spam Watch & Field-Device Watchdog | `Growth & Cross-Industry` | false |
| `statera-forge` | Statera Forge (Maintainer Control Plane) | `Platform Engineering & Governance` | false |
| `workspace-studio` | Workspace Studio & Org Tools | `Community & Governance` | false |
| `decision-inbox` | Decision Inbox & Attention Filter | `Communications & CRM` | false |
| `prompt-commons` | AI Commons & Spare-Credit Prompt Queue | `Community & Governance` | false |
| `upgrade-consolidation` | Upgrades & Release Consolidation | `Community & Governance` | false |

### Vertical Starter Profiles (`crates/statera-core/src/modules/profiles.rs`)

- **`minimal-books`** — Minimal German Books & Core Workspace (Solo/Freelance)
- **`community-custom`** — Custom Organization Base (Clubs, Clinics, Co-ops)
- **`hospitality-starter`** — Restaurant & Venue Essentials (Clean Start)
- **`hospitality-de`** — Hospitality & Multi-Venue Gastro (DE)
- **`ghost-kitchen-de`** — Ghost Kitchen & Delivery-Only Brand (DE)
- **`fine-dining-de`** — Fine Dining & Wine Bistro (No Delivery Apps)
- **`ngo-verein-de`** — NGO, Charity & Gemeinnuetziger Verein (e.V. / SKR42)
- **`ngo-international`** — International Nonprofit, Foundation & Chapter Network
- **`community-chapter-de`** — Community & Multi-City Chapter Hub (SKR42)
- **`university-lab-de`** — University Chair, Research Lab & Institute (Drittmittel + Science OS)
- **`agency-crm`** — Marketing Agency & Client Operations
- **`retail-pos`** — Retail Shop & Offline Edge POS
- **`services-trades`** — Services, Trades & Field Ops
- **`manufacturing-mrp`** — Manufacturing & Multi-Level BoM
- **`property-estate`** — Property, Leases & Holding GmbH
- **`fleet-vehicles`** — Fleet & Delivery Vehicles
- **`repairs-workshop`** — Repairs & Equipment Maintenance
- **`haccp-temp-log`** — HACCP Kitchen Fridge & Cold-Chain Log
- **`sommelier-cellar`** — Wine Cellar & Vintage Allocation
- **`ngo-donors-skr42`** — NGO Donations & § 10b EStG Receipts (SKR42)
- **`ngo-members-dues`** — NGO Members, SEPA Dues & Volunteers
- **`ngo-zpp-packets`** — ZPP § 20 SGB V Prevention Course Packets
- **`ngo-social-relay`** — NGO Event Broadcast, Owner Pings & Community Groups
- **`uni-grants-drittmittel`** — University Grants & Drittmittel Cost Centers
- **`uni-lab-instruments`** — Lab Instruments & Safety-Briefing Booking
- **`uni-hiwi-contracts`** — HiWi / PhD Contracts & WissZeitVG Radar
- **`community-mentoring-commitments`** — Volunteer Commitments & S1–S8 Mentoring
- **`community-courses-zpp-de`** — ZPP § 20 SGB V Prevention Courses
- **`community-volunteers-reimbursements`** — Volunteer Reimbursements & Expense Ledger
- **`community-outreach-venues`** — Outreach Venues & Multi-City Chapters
- **`community-governance-commons`** — Live Ideas, Focus Queue & Role Toolkits
- **`community-meeting-voice-intake`** — Meeting Bot & Voice-Note Intake
- **`community-consent-shred-ledger`** — Art. 9 Consent & Verified Deletion Ledger
- **`growth-whatsapp-campaigns`** — WhatsApp Campaign Engine (Rate-Limited)
- **`growth-media-dub-pipeline`** — Multilingual Media & Dubbing Pipeline
- **`growth-compute-gateway`** — GPU/LLM Compute Capability Gateway
- **`growth-city-event-press`** — City Event & Press Contact Portal
- **`growth-pledge-goals`** — Festival Pledge & Team Challenges
- **`growth-seo-aeo-ads`** — SEO/AEO llms.txt & Ads CPA Ops
- **`growth-hardware-rfq`** — Hardware & Event RFQ Evaluator

## 3. Rust Crates & Subsystem Map

### `statera-core` (`crates/statera-core/src/`)

| Subdir | Files | LOC | Key Modules |
|---|---:|---:|---|
| `(root)` | 39 | 11,484 | `agent_gate.rs`, `agent_manifest.rs`, `attribution.rs`, `bank_drivers.rs`, `calm_mail.rs`, `cartridge_registry.rs`, `commerce.rs`, `connectors.rs` (+31) |
| `banking` | 2 | 912 | `mod.rs`, `qr.rs` |
| `decision_inbox` | 2 | 642 | `mod.rs`, `types.rs` |
| `delivery` | 4 | 1,423 | `adapters.rs`, `drivers.rs`, `mod.rs`, `outbound.rs` |
| `docvault` | 3 | 972 | `classifier.rs`, `extract.rs`, `mod.rs` |
| `meeting_crm` | 2 | 832 | `extract.rs`, `mod.rs` |
| `modules` | 2 | 721 | `mod.rs`, `profiles.rs` |
| `ngo` | 2 | 758 | `mod.rs`, `syndicator.rs` |
| `pons_inspect` | 2 | 583 | `mod.rs`, `scanner.rs` |
| `remote_desk_kvm` | 2 | 534 | `adapters.rs`, `mod.rs` |
| `statutory_rules` | 2 | 639 | `mod.rs`, `parser.rs` |
| `support_desk` | 2 | 566 | `mod.rs`, `types.rs` |
| `verified_kernels` | 7 | 337 | `agent_spend_gate.rs`, `arbzg_minijob.rs`, `en16931_vat.rs`, `hgb_consolidation.rs`, `interval_booking.rs`, `mod.rs`, `voucher_liability.rs` |
| `workspace_studio` | 2 | 662 | `catalog.rs`, `mod.rs` |

### Cryptography Crate (`crates/` crypto library)

| Subdir | Files | LOC | Key Modules |
|---|---:|---:|---|
| `(root)` | 7 | 2,331 | `age_interop.rs`, `crypto_ops.rs`, `lib.rs`, `seal.rs`, `secret_io.rs`, `tls.rs`, `webauthn_reg.rs` |

### `statera-store` (`crates/statera-store/src/`)

| Subdir | Files | LOC | Key Modules |
|---|---:|---:|---|
| `(root)` | 19 | 6,753 | `bank_drivers_store.rs`, `blackbox_store.rs`, `calm_mail_history.rs`, `calm_mail_store.rs`, `compliance_2027_store.rs`, `connectors_store.rs`, `cutover.rs`, `edge_tuning_store.rs` (+11) |
| `auth` | 4 | 1,940 | `mod.rs`, `passkey_invites.rs`, `passkey_login.rs`, `stepup.rs` |
| `banking_rails` | 4 | 961 | `ebics.rs`, `fints.rs`, `mod.rs`, `mt940.rs` |
| `bridges` | 1 | 454 | `mod.rs` |
| `compliance` | 1 | 379 | `mod.rs` |
| `dag` | 2 | 735 | `actions.rs`, `mod.rs` |
| `db` | 5 | 2,139 | `companies.rs`, `ledger.rs`, `mod.rs`, `stock.rs`, `verify.rs` |
| `decision_inbox_store` | 4 | 1,436 | `items.rs`, `mod.rs`, `rules.rs`, `verdicts.rs` |
| `delivery_store` | 4 | 1,835 | `mod.rs`, `orders.rs`, `settlement.rs`, `sync.rs` |
| `edge_hr` | 2 | 867 | `mod.rs`, `service_desk.rs` |
| `edge_ops_store` | 2 | 784 | `mod.rs`, `overview.rs` |
| `enterprise_acct` | 4 | 1,545 | `mod.rs`, `peppol_reports.rs`, `peppol_xml.rs`, `reconcile_budgets.rs` |
| `ext_wasm` | 1 | 489 | `mod.rs` |
| `forge_store` | 2 | 577 | `mod.rs`, `releases.rs` |
| `german` | 18 | 6,505 | `datev_gobd_elster.rs`, `einvoice_cii.rs`, `einvoice_parse.rs`, `mod.rs`, `pades.rs`, `pdf_a3_assets.rs`, `pdf_gutschein.rs`, `pdf_zugferd.rs` (+10) |
| `growth_v4` | 5 | 1,836 | `agency_ai.rs`, `comms_cal.rs`, `dsgvo_erasure.rs`, `dsgvo_links.rs`, `mod.rs` |
| `gutschein_store` | 3 | 1,343 | `fulfill_pdf.rs`, `guarantee_lifecycle.rs`, `mod.rs` |
| `meetings_store` | 5 | 1,509 | `brief_ask.rs`, `mod.rs`, `promises_brief.rs`, `recap_demo.rs`, `types.rs` |
| `migrate_erp` | 2 | 515 | `mod.rs`, `types.rs` |
| `ngo_store` | 4 | 1,819 | `funds_courses.rs`, `mod.rs`, `outreach_studio_watch.rs`, `social_syndicator.rs` |
| `ops` | 4 | 1,668 | `cms_html_guard.rs`, `cms_lint.rs`, `mod.rs`, `social_ticketing.rs` |
| `ota_store` | 2 | 792 | `mod.rs`, `overview.rs` |
| `prompt_commons_store` | 3 | 840 | `donor.rs`, `mod.rs`, `tasks.rs` |
| `remote_kvm_store` | 2 | 632 | `mod.rs`, `sessions.rs` |
| `reputation_store` | 2 | 748 | `mod.rs`, `overview.rs` |
| `reservations_store` | 3 | 1,456 | `lifecycle.rs`, `mod.rs`, `waitlist_reviews.rs` |
| `schema` | 33 | 4,985 | `migrations.rs`, `mod.rs`, `tables_auth_reservations.rs`, `tables_blackbox.rs`, `tables_calm_mail.rs`, `tables_commerce.rs`, `tables_core.rs`, `tables_crm_ops.rs` (+25) |
| `science_lab_store` | 2 | 778 | `mod.rs`, `overview.rs` |
| `seed` | 6 | 1,851 | `demo_ops.rs`, `demo_phase17.rs`, `demo_phase18.rs`, `demo_phase19.rs`, `demo_phase20_ota.rs`, `mod.rs` |
| `slice10` | 8 | 3,064 | `bills_edits.rs`, `campaigns_forms.rs`, `kds_sign.rs`, `mod.rs`, `orders.rs`, `pos_split_tasks.rs`, `render.rs`, `stock_admin.rs` |
| `slice2` | 2 | 860 | `fiscal.rs`, `mod.rs` |
| `slice34` | 4 | 1,367 | `commerce.rs`, `mod.rs`, `pos.rs`, `tokens.rs` |
| `slice5` | 3 | 1,064 | `assets_fifo.rs`, `mod.rs`, `subs_rental.rs` |
| `slice6` | 5 | 1,625 | `contacts.rs`, `crm_import.rs`, `mod.rs`, `pipelines.rs`, `workflows_snaps.rs` |
| `slice7` | 4 | 1,504 | `attribution.rs`, `capi_roas.rs`, `inbox.rs`, `mod.rs` |
| `slice8` | 5 | 2,123 | `banking.rs`, `docvault.rs`, `hospitality.rs`, `mod.rs`, `pdf_ocr.rs` |
| `slice9` | 8 | 3,274 | `chatter_banquet.rs`, `contacts_bank.rs`, `esign.rs`, `hr_ledger.rs`, `mod.rs`, `pos_floor.rs`, `pos_reservations.rs`, `workflows.rs` |
| `social_autopilot_store` | 2 | 756 | `mod.rs`, `overview.rs` |
| `staff_diag_store` | 2 | 765 | `mod.rs`, `overview.rs` |
| `support_desk` | 6 | 2,216 | `kb.rs`, `mod.rs`, `otp_actions.rs`, `sessions.rs`, `tickets.rs`, `types.rs` |
| `transports` | 4 | 1,461 | `mail_sync.rs`, `mod.rs`, `payments.rs`, `payments_reconcile.rs` |
| `tse` | 3 | 1,290 | `dsfinvk.rs`, `kassenmeldung.rs`, `mod.rs` |
| `upgrades_store` | 4 | 1,286 | `mod.rs`, `polls.rs`, `proposals.rs`, `train.rs` |
| `wms_mrp` | 2 | 702 | `mod.rs`, `recipes_quality.rs` |
| `workspace_studio_store` | 5 | 903 | `mod.rs`, `mutations.rs`, `overview.rs`, `persist.rs`, `view.rs` |

### `statera-cli` (`crates/statera-cli/src/`)

| Subdir | Files | LOC | Key Modules |
|---|---:|---:|---|
| `(root)` | 13 | 3,924 | `banking_live.rs`, `compliance_api.rs`, `door.rs`, `egress.rs`, `fiscal_api.rs`, `growth_v4_api.rs`, `json2.rs`, `json2_ops.rs` (+5) |
| `cli` | 17 | 6,087 | `agent_cli.rs`, `args.rs`, `args_ops.rs`, `commerce_ops.rs`, `container_cli.rs`, `dr_bundle.rs`, `dr_stage.rs`, `growth_ops.rs` (+9) |
| `cli/oracle` | 4 | 1,456 | `cases_phase3.rs`, `cases_phase4.rs`, `cases_phase5.rs`, `mod.rs` |
| `enterprise_api` | 2 | 419 | `mod.rs`, `wms_hr_api.rs` |
| `mcp` | 15 | 5,025 | `blackbox_tools.rs`, `decision_inbox_tools.rs`, `intake_tools.rs`, `meeting_tools.rs`, `mod.rs`, `onboarding_defs.rs`, `onboarding_tools.rs`, `ops_tools.rs` (+7) |
| `ops_api` | 2 | 729 | `cms_ticketing.rs`, `mod.rs` |
| `support_api` | 8 | 2,551 | `admin_kb.rs`, `agent.rs`, `crawler_assist.rs`, `mod.rs`, `portal_assets.rs`, `public_otp_portal.rs`, `public_widget.rs`, `widget_loader.rs` |
| `transports` | 11 | 4,678 | `delivery_outbox.rs`, `dispatcher.rs`, `imap_client.rs`, `imap_discovery.rs`, `mail_api.rs`, `mail_mime.rs`, `mail_sync_svc.rs`, `mod.rs` (+3) |
| `v2_api` | 7 | 3,031 | `banquet_docs.rs`, `bootstrap.rs`, `commerce_bank.rs`, `crm_inbox.rs`, `growth_team.rs`, `mod.rs`, `pos_sign.rs` |
| `v3_api` | 47 | 17,320 | `agent_native_api.rs`, `ai_probe.rs`, `ai_runner.rs`, `backup_onboarding_api.rs`, `bank_drivers_api.rs`, `banquet_docs.rs`, `banquet_quote_helper.rs`, `blackbox_api.rs` (+39) |
| `v3_api/gutschein_api` | 2 | 891 | `admin.rs`, `mod.rs` |
| `web` | 10 | 3,462 | `auth.rs`, `blackbox_ring.rs`, `google_sso.rs`, `live.rs`, `mod.rs`, `module_gate.rs`, `origin_security.rs`, `passkey_routes.rs` (+2) |

## 4. Frontend UI Map (`ui/app/src/`)

| Folder | Files | LOC | Key Views / Components |
|---|---:|---:|---|
| `(root)` | 8 | 1,937 | `App.tsx`, `api.ts`, `api_ngo.ts`, `humanize.ts`, `main.tsx`, `routes.ts`, `types.ts`, `webauthn.ts` |
| `blackbox` | 2 | 469 | `blackboxLog.ts`, `blackboxRecorder.ts` |
| `components` | 39 | 11,708 | `AdaptiveBentoGrid.tsx`, `AgentNativeDiscoveryCard.tsx`, `AgentPluginBuilderBanner.tsx`, `AmbientLifeline.tsx`, `AppSidebar.tsx`, `AppStorePluginCards.tsx`, `AppStoreRemoteBar.tsx`, `BlackboxReplayModal.tsx` (+31) |
| `hooks` | 2 | 202 | `useAccessibleTablists.ts`, `useEscapeKey.ts` |
| `i18n` | 5 | 934 | `ar.ts`, `de.ts`, `en.ts`, `hi.ts`, `index.ts` |
| `layout` | 2 | 199 | `overviewLayouts.ts`, `useViewportProfile.ts` |
| `styles` | 5 | 2,020 | `adaptive.css`, `components.css`, `organic.css`, `tokens.css`, `views.css` |
| `sync` | 1 | 171 | `syncGuard.ts` |
| `types` | 7 | 1,672 | `calmMail.ts`, `core.ts`, `meetings.ts`, `modules.ts`, `ops.ts`, `support.ts`, `workspace_decisions.ts` |
| `views` | 37 | 12,153 | `AccountingView.tsx`, `AppStoreView.tsx`, `BanquetView.tsx`, `CommunityHomeView.tsx`, `ContactsView.tsx`, `DecisionInboxView.tsx`, `DocumentsView.tsx`, `EdgeOpsView.tsx` (+29) |
| `views/accounting` | 7 | 2,267 | `AssetsReportsTab.tsx`, `BankDriversTab.tsx`, `BankReconcileTab.tsx`, `InvoicesBillsTab.tsx`, `TaxAuditReadinessCard.tsx`, `TaxDeductionCard.tsx`, `TaxFilingTab.tsx` |
| `views/banquet` | 1 | 494 | `BanquetModals.tsx` |
| `views/contacts` | 1 | 286 | `ContactModals.tsx` |
| `views/decisions` | 4 | 331 | `DecisionDetail.tsx`, `DecisionPiles.tsx`, `TasteRulesPane.tsx`, `labels.ts` |
| `views/inbox` | 7 | 2,025 | `CalmMailActions.tsx`, `CalmMailBar.tsx`, `ContactInspectorPane.tsx`, `EmailMessageCard.tsx`, `InboxComposerForm.tsx`, `InboxThreadList.tsx`, `inboxDrafts.ts` |
| `views/marketing` | 5 | 1,830 | `CampaignsFormsTab.tsx`, `SentimentRadarPanel.tsx`, `SocialAutopilotPanel.tsx`, `WebPresenceReachPanel.tsx`, `WorkflowsTab.tsx` |
| `views/meetings` | 6 | 1,697 | `MeetingAskGraphTab.tsx`, `MeetingBriefTab.tsx`, `MeetingImportModal.tsx`, `MeetingListDetailTab.tsx`, `MeetingPromisesTab.tsx`, `MeetingRecapComposer.tsx` |
| `views/pipeline` | 1 | 155 | `DealModal.tsx` |
| `views/pos` | 7 | 2,546 | `PosAddTableModal.tsx`, `PosCheckPane.tsx`, `PosDeliveryChannelsPanel.tsx`, `PosDeliveryTab.tsx`, `PosKdsVouchersTab.tsx`, `PosReservationsTab.tsx`, `PosZCloseTab.tsx` |
| `views/projects` | 1 | 265 | `ProjectAgentModal.tsx` |
| `views/prompts` | 3 | 717 | `DonorSettingsTab.tsx`, `PowerCliMcpTab.tsx`, `QueueTab.tsx` |
| `views/support` | 3 | 836 | `SupportKbPanel.tsx`, `SupportTicketsPanel.tsx`, `SupportWidgetStudio.tsx` |
| `views/upgrades` | 4 | 1,071 | `FeaturePollsTab.tsx`, `GithubLinkTab.tsx`, `ProposalsTab.tsx`, `ReleaseTrainTab.tsx` |
| `views/workspace` | 6 | 603 | `BaselineTab.tsx`, `DriveGuideTab.tsx`, `QuietHygieneTab.tsx`, `TeamsSnapshotTab.tsx`, `ToolCard.tsx`, `ToolsDirectoryTab.tsx` |

## 5. Formal Proofs & Spec-Synthesized Kernels (`proof/` + `specifications/`)

- **Specs (`specs/`):** 6 synthesized specs via `scripts/spec_synth.py --check`
- **Core Proof Modules (`proof/`):** 53 spec files
- **Generated Spec Proofs (`proof/generated/`):** 6 synthesized spec files
- **Verification Command:** `./proof/check.sh` (55 modules, 527 theorems, 0 unproven axioms, 60 compiled modules audited)

## 6. Critical Entry Points & Verification Gates (Read This First After Reset)

| Concern | Canonical Files |
|---|---|
| Auth, Passkey-only, CSRF, `de_prod` latch | `crates/statera-cli/src/web/auth.rs`, `passkey_routes.rs`, `origin_security.rs`; `crates/statera-store/src/auth/` |
| Module Gating (HTTP / `/json/2/` / MCP / SSE) | `crates/statera-cli/src/web/module_gate.rs`, `json2.rs`, `mcp/mod.rs`, `v3_api/mod.rs`, `v2_api/bootstrap.rs` |
| German Tax, DATEV EXTF v700, ELSTER, GoBD Z3 | `crates/statera-store/src/german/datev_gobd_elster.rs`, `steuerberater_pack.rs`, `tax_suite.rs`, `tax_audit_store.rs` |
| E-Invoicing (XRechnung 3.0.2, ZUGFeRD, PEPPOL) | `crates/statera-store/src/german/xrechnung.rs`, `einvoice_cii.rs`, `pdf_zugferd.rs`; `enterprise_acct/peppol_xml.rs` |
| POS, BSI TSE, DSFinV-K, Pfand, Gutscheine | `crates/statera-core/src/hospitality.rs`; `crates/statera-store/src/tse/`, `slice9/pos_floor.rs`, `delivery_store/`; `gutschein_api/` |
| HGB § 290/§ 311 Consolidation | `crates/statera-store/src/enterprise_acct/mod.rs`, `db/companies.rs`, `db/ledger.rs` |
| Signed Audit Chain, Vault & DR Restore | `seal.rs`, `secret_io.rs`, `vault_pq.rs`, `db/verify.rs`, `cli/dr_bundle.rs` |
| Remote Desk & IP-KVM (TailRemote + Sidecars) | `crates/statera-core/src/remote_desk_kvm/adapters.rs`, `remote_kvm_store/`, `remote_kvm_api.rs`, `RemoteDeskKvmPanel.tsx` |
| Signed OTA & Statutory Rulepacks | `crates/statera-core/src/ota_update.rs`, `statutory_rules/`; `crates/statera-store/src/ota_store/`, `compliance_2027_store.rs`; `cli/ota_cli.rs`, `rules_cli.rs` |

### Quick Gates
```bash
node ui/app/scripts/ui_honesty_check.mjs && ./proof/check.sh
cd ui/app && npm test && npm run build
cargo clippy --locked --workspace --all-targets -- -D warnings && cargo test --locked --workspace --no-fail-fast
```

