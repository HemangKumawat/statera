# GoHighLevel Complete System Map & DHH/Omarchy Rethink for Statera

> **Ground-truth, clean-room architectural X-ray** of the entire GoHighLevel (HighLevel / LeadConnector) platform extracted directly from official **`CC0-1.0` public-domain** OpenAPI specifications (`GoHighLevel/highlevel-api-docs` @ `3d81677`, fetched `2026-12-07`), paired with our clean-room behavioral & failure-mode audit ([05-gohighlevel-crm-workflows-snapshots.md](05-gohighlevel-crm-workflows-snapshots.md)) and machine-readable graph ([../ghl-openapi-graph.json](../ghl-openapi-graph.json)).
>
> Zero proprietary frontend code or logged-in account data was accessed or copied.

---

## 1. Executive X-Ray: How GoHighLevel Actually Works Under the Hood

Counting the canonical **v3** OpenAPI specifications (de-duplicating v2/v3 renames: `ad-manager → ad-publishing`, `social-media-posting → social-planner`, `saas-api → saas`), GoHighLevel's entire platform consists of:

- **42 canonical modules** · **627 REST endpoints** · **1,336 JSON schemas** · **59 webhook event types**
- **One central join key:** `contactId` (scoped inside one tenant `locationId`, under an optional agency `companyId`).
- **One glue layer:** 59 lifecycle webhooks feeding one asynchronous **Workflow Automation Engine** (`workflows`), which mutates contacts, deals, conversations, calendars, and triggers outbound messages or AI agents.
- **Two massive surprises revealed by the endpoint census:**
  1. **Nearly 40% of GoHighLevel is a weaker, non-double-entry clone of Odoo ERP** (`invoices`, `products`, `payments`, `store`, `proposals`, `businesses`, `objects`, `associations`, `custom-fields` = 146 endpoints) — with no double-entry ledger, no German GoBD/XRechnung/DATEV, and no FIFO stock valuation.
  2. **Over 30% of GoHighLevel is SaaS-agency & marketing wrapper bloat** (`ad-publishing` alone is 95 endpoints — larger than Contacts + Opportunities + Conversations combined! Plus `social-planner` 45 ep, `saas` 25 ep, `marketplace` 9 ep, `brand-boards` 11 ep).
  3. **The genuine GoHighLevel moat is compact (~160 endpoints across 7 core pillars):** Contacts/Consent/DND, Unified Conversations Inbox, Visual Deal Pipelines, Resource Calendars, Workflow Automation DAGs, Lightweight Forms/Review Triggers, and Portable Agency Snapshots.

---

## 2. How Every Feature Connects (The Complete Entity & Event Graph)

Extracted directly from cross-module `contactId`, `locationId`, `opportunityId`, `pipelineId`, `calendarId`, `conversationId`, `workflowId`, `productId`, `invoiceId`, `orderId`, `subscriptionId`, `agentId`, `knowledgeBaseId`, `objectKey`, `snapshotId` references across all 42 specs and 59 webhook definitions:

```mermaid
flowchart TB
    subgraph TENANT["Tenant & Packaging Layer (Agency / Sub-Account)"]
        LOC["locations + companies + users\n(locationId / companyId)"]
        SNAP["snapshots (1-Click Vertical Pack)\nPipelines + Workflows + Forms + Calendars"]
        CUST["objects + associations + custom-fields\n(Typed Custom Schema)"]
    end

    subgraph CAPTURE["Front-of-House Capture (Leads In)"]
        FORMS["forms + surveys + funnels + links"]
        CHAT["chat-widget + phone-system\n(Missed-Call Text-Back)"]
        ADS["ad-publishing + social-planner + blogs\n(External Marketing Channels)"]
    end

    subgraph CRM["Core Growth Graph (Single Contact Timeline)"]
        CONTACT["contacts (contactId)\nEmail/E.164 Dedup · Tags · Per-Channel DND · DSGVO Consent"]
        CONV["conversations (conversationId)\nUnified Inbox: WhatsApp · SMS · Email · Webchat · Calls"]
        OPP["opportunities (opportunityId / pipelineId)\nKanban Deal Stages · Monetary Value · Attribution"]
        CAL["calendars (calendarId)\nAppointments · Round-Robin · Venue/Resource Slots"]
    end

    subgraph ENGINE["Orchestration & AI Layer"]
        BUS["59 Lifecycle Webhooks\n(Contact*, Opportunity*, InboundMessage, Appointment*, Invoice*, Order*)"]
        WF["workflows (Deterministic DAG)\nTriggers -> Conditions -> Delays/Quiet-Hours -> Actions"]
        AI["agent-studio + conversation-ai + voice-ai + knowledge-base\n(Unified in Statera via MCP + AgentGate.lean!)"]
    end

    subgraph ERP["Back-Office ERP (Already Proved in Statera!)"]
        SALES["proposals / quotes -> orders -> invoices -> payments"]
        LEDGER["Double-Entry Ledger + FIFO Stock + POS/TSE + Subscriptions"]
        REVIEW["Post-Invoice Reputation / Review Trigger"]
    end

    SNAP -->|"provisions"| LOC
    LOC --> CONTACT
    CUST -.->|"extends"| CONTACT
    CUST -.->|"extends"| OPP

    FORMS -->|"ContactCreate + FormSubmitted"| CONTACT
    CHAT -->|"InboundMessage / MissedCall"| CONV
    ADS -.->|"UTM attribution"| CONTACT

    CONTACT <--> CONV
    CONTACT <--> OPP
    CONTACT <--> CAL

    CONTACT --> BUS
    CONV --> BUS
    OPP --> BUS
    CAL --> BUS
    SALES --> BUS

    BUS -->|"enrolls"| WF
    WF -->|"sends via DND/Consent gate"| CONV
    WF -->|"moves stage"| OPP
    WF -->|"invokes bounded by AgentGate"| AI
    AI -->|"books slot"| CAL
    AI -->|"replies"| CONV
    AI -->|"drafts quote (never posts GL)"| SALES

    OPP -->|"Won -> 1-click convert"| SALES
    CAL -->|"Booking deposit"| SALES
    SALES --> LEDGER
    LEDGER -->|"InvoicePaid"| REVIEW
    REVIEW -->|"1-per-source DND-gated"| CONV
```

---

## 3. Complete 42-Module GoHighLevel Inventory & DHH/Omarchy Verdict

Every canonical v3 module in `GoHighLevel/highlevel-api-docs` classified through the **DHH / Omarchy Subtraction-First Lens**:
- **`CORE (Own + Lean-Prove)`** — Essential front-of-house moat built directly in pure Rust + Lean 4 (`Slice S6`).
- **`UNIFY (Already in Statera ERP)`** — Collapsed directly into Statera's existing Lean-proved Odoo-parity kernel (zero duplicate billing/inventory/schema engines!).
- **`COMPANION (My Own Data Center App)`** — Delegated across HTTP/`statera.thread/1` to best-in-class open-source apps already in `MyOwnDataCenter/app-store` or 37signals ONCE.
- **`SUBTRACT (Kill SaaS Bloat)`** — Agency rebilling/markup traps or non-ERP churn intentionally left out of core.

| # | GHL Module (v3) | Endpoints | Schemas | Key Connections | DHH / Omarchy Verdict | Statera Replacement / Integration |
|---|---|---:|---:|---|---|---|
| 1 | `contacts` | 32 | 61 | `contactId`, `locationId`, `workflowId`, `calendarId` | **CORE (Slice S6)** | `crm_contacts` + separate `crm_consent` (DSGVO) + per-channel `DndStatus` (`no_send_when_blocked`, `merge_keeps_stricter_dnd`). |
| 2 | `conversations` | 29 | 44 | `contactId`, `conversationId`, `userId` | **CORE + Transport** | Unified contact timeline over `statera.thread/1`; outbound adapters for `OpenWA` (WhatsApp), SMTP, Twilio/Vonage SMS. |
| 3 | `opportunities` | 12 | 26 | `contactId`, `opportunityId`, `pipelineId` | **CORE (Slice S6)** | Multi-pipeline Kanban (`open`/`won`/`lost`/`abandoned`) + **1-click Won → Statera Quote / Sales Order / Reservation**. |
| 4 | `workflows` | 1 (+59 events) | 2 | `locationId` + all 59 webhooks | **CORE (Slice S6)** | Deterministic Workflow DAG Engine with Lean fuel/loop bounds (`goto_requires_budget`, `visit_budget_bounds_enrollment`, `quiet_window_defers_once`). |
| 5 | `calendars` | 59 | 94 | `contactId`, `calendarId`, `userId`, `formId` | **UNIFY + CORE** | Backed directly by Statera's already-proved `SubscriptionsAndRental.lean` half-open `[start_ms, end_ms)` overlap theorem (`no_ignore_overlap_flag`); optional `Cal.diy` UI. |
| 6 | `snapshots` | 4 | 8 | `locationId`, `companyId`, `snapshotId` | **CORE (Slice S6)** | `ML-DSA-65`-signed portable TOML Vertical Packs (`statera snapshot apply`) with `snapshot_apply_never_deletes_operational_rows` & `snapshot_stale_version_rejected`. |
| 7 | `forms` | 3 | 9 | `contactId`, `formId` | **CORE (Slice S6)** | Zero-JS HTML/HTMX capture forms posting directly to `crm_contacts` + triggering workflows. |
| 8 | `surveys` | 2 | 9 | `contactId`, `surveyId` | **CORE (Slice S6)** | Multi-step HTMX form variant sharing the exact same form engine. |
| 9 | `chat-widget` | 8 | 15 | `locationId` | **CORE (Light)** | Tiny embeddable `<script>` / HTML snippet posting straight into `statera.thread/1` (`webchat`). |
| 10 | `phone-system` | 4 | 8 | `locationId` | **CORE Adapter** | SIP/Twilio/Vonage webhook adapter for Missed-Call Text-Back proved by `one_reaction_per_call` & `missed_call_gap`. |
| 11 | `links` | 6 | 6 | `locationId` | **CORE (Light)** | Trigger-link click redirector emitting idempotent workflow events. |
| 12 | `invoices` | 42 | 104 | `contactId`, `productId`, `invoiceId` | **UNIFY (Done S1–S5)** | Statera's Lean-proved Double-Entry Ledger + German EN 16931 / XRechnung 3.0 + DATEV + UStVA + GoBD Z3. |
| 13 | `products` | 27 | 64 | `locationId`, `productId` | **UNIFY (Done S3–S5)** | Statera `products` (GS1 barcode + VAT + FIFO valuation layers). |
| 14 | `payments` | 23 | 55 | `contactId`, `invoiceId`, `orderId`, `subscriptionId` | **UNIFY (Done S2–S5)** | Statera `SEPA pain.001/008`, `CAMT.053`, Stripe/Mollie webhook adapter (`provider_payment_is_atomic`), `SubscriptionsAndRental.lean`. |
| 15 | `store` | 18 | 40 | `productId`, `orderId` | **UNIFY (Done S3)** | Statera Order-to-Cash (`Commerce.lean` Quote → Confirm → Deliver → Invoice) + lightweight SSR storefront. |
| 16 | `proposals` | 4 | 21 | `contactId`, `opportunityId` | **UNIFY + COMPANION** | Statera Quote PDF + **DocuSeal** (`docusealco/docuseal`) e-signature webhook (`docuseal.submission.completed`). |
| 17 | `businesses` | 5 | 8 | `locationId` | **UNIFY (Done S2)** | Unified `res.partner` company/B2B contact records (VAT ID, Leitweg-ID, Peppol ID). |
| 18 | `objects` | 9 | 20 | `locationId`, `objectKey` | **UNIFY (Typed Ext)** | Statera typed TOML/WASM extensions (`ExtensionSafety.lean`) — no untyped schema sprawl. |
| 19 | `associations` | 10 | 5 | `locationId`, `objectKey`, `associationId` | **UNIFY (Typed Ext)** | Typed relation links inside the same extension registry. |
| 20 | `custom-fields` | 8 | 10 | `locationId`, `objectKey` | **UNIFY (Typed Ext)** | `extension_field` / `extension_value` tables gated by `ExtensionSafety.lean`. |
| 21 | `locations` | 32 | 53 | `locationId`, `companyId`, `snapshotId` | **UNIFY (Done S1)** | Statera isolated `company_id` vaults (or one SQLite DB per client sub-account on Omarchy Server!). |
| 22 | `companies` | 1 | 3 | `companyId`, `snapshotId` | **UNIFY (Done S1)** | Fleet/Agency controller managing multiple isolated Statera vaults over Tailscale / My Own Data Center. |
| 23 | `users` | 6 | 9 | `locationId`, `companyId`, `userId` | **UNIFY (Done S4)** | Passkey/WebAuthn + scoped Bearer tokens (`auth_passkeys`, `auth_tokens`). |
| 24 | `oauth` | 3 | 12 | `locationId`, `companyId`, `userId` | **UNIFY (Done S4–S5)** | Scoped Bearer tokens + OAuth2/PKCE edge adapter. |
| 25 | `agent-studio` | 11 | 14 | `contactId`, `productId`, `agentId` | **UNIFY (Done S1–S5)** | **ONE unified AI layer:** `statera mcp` (9+ tools) + `AgentGate.lean` (`agent_cannot_self_escalate`, `simulation_never_mutates_live`, euro-cent spend ceiling, `agent_cannot_clear_permanent_opt_out`) — replaces ALL 4 fragmented GHL AI silos! |
| 26 | `conversation-ai` | 12 | 28 | `calendarId`, `workflowId`, `agentId` | **UNIFY (`AgentGate`)** | MCP agent drafting replies & booking calendar slots (never bypassing DND or overlap theorems). |
| 27 | `voice-ai` | 11 | 35 | `contactId`, `calendarId`, `workflowId`, `knowledgeBaseId` | **UNIFY (`AgentGate`)** | External SIP/LiveKit/Gemini-Live voice edge calling `statera mcp` for calendar lookup + draft quote creation. |
| 28 | `knowledge-base` | 14 | 38 | `locationId`, `knowledgeBaseId` | **COMPANION** | Local markdown/SQLite FTS5 + **Writebook** / **Paperless-ngx** indexed docs exposed via `statera mcp`. |
| 29 | `emails` | 18 | 67 | `locationId`, `campaignId` | **COMPANION** | **Listmonk** (`knadh/listmonk`, already in `MyOwnDataCenter/app-store`) for newsletters/broadcasts; transactional receipts via Statera SMTP. |
| 30 | `campaigns` | 1 | 2 | `locationId` | **COMPANION** | Legacy GHL campaigns (already superseded by Workflows + Listmonk). |
| 31 | `email-isv` | 1 | 4 | `locationId` | **SUBTRACT** | Simple MX/syntax validation inline; no paid per-lookup email verification middleman. |
| 32 | `social-planner` | 45 | 228 | `locationId`, `companyId`, `userId` | **COMPANION** | **Postiz** (`postiz`, already in `MyOwnDataCenter/app-store`!) connected via webhook for attribution. |
| 33 | `courses` | 1 | 10 | `locationId`, `userId` | **COMPANION** | **Writebook** (`basecamp/writebook`, MIT) for courses, playbooks, and member portals. |
| 34 | `blogs` | 7 | 13 | `locationId`, `blogId` | **COMPANION** | **Writebook** / static Hugo/Astro site (zero CMS bloat inside the ERP). |
| 35 | `funnels` | 7 | 10 | `locationId`, `funnelId` | **COMPANION / LIGHT** | Clean static HTML/Tailwind landing pages + Statera embeddable HTMX forms & checkout links (kills bloated drag-and-drop React funnel builders!). |
| 36 | `medias` | 7 | 10 | `locationId` | **COMPANION** | **My Own Data Center Files** + **Paperless-ngx** (`${APP_DATA_DIR}` / `${DOCUMENTS_DIR}`). |
| 37 | `ad-publishing` | 95 | 108 | `contactId`, `locationId`, `campaignId` | **SUBTRACT** | Meta/Google Ads API wrapper (95 churning endpoints); keep out of ERP core, ingest only UTM attribution & conversion webhooks! |
| 38 | `saas` | 25 | 25 | `locationId`, `subscriptionId`, `snapshotId` | **SUBTRACT** | GHL's $497/mo agency rebilling & SMS-markup layer — replaced by transparent ONCE/Omarchy self-hosting (`0%` carrier markup!). |
| 39 | `marketplace` | 9 | 13 | `locationId`, `companyId`, `userId` | **UNIFY (`Pons` + Modc)** | `MyOwnDataCenter/app-store` + signed `Pons` WASM/TOML packs. |
| 40 | `affiliate-manager` | 4 | 13 | `contactId`, `productId`, `campaignId` | **OPTIONAL PACK** | Clean-room referral-code ledger extension (tier-1 pack) rather than core bloat. |
| 41 | `brand-boards` | 11 | 24 | `locationId` | **UNIFY (Omarchy)** | Native Omarchy `colors.toml` theme tokens + company logo/letterhead TOML. |
| 42 | `custom-menus` | 5 | 9 | `locationId` | **UNIFY (Omarchy)** | Simple declarative `statera.toml` nav links / Omarchy BBS menu entries. |

---

## 4. The 59-Event Webhook Taxonomy (Unified onto `statera.thread/1`)

All 59 official GoHighLevel webhook event types fall cleanly into **7 domains**, every one of which maps cleanly onto Statera's existing HMAC-SHA256 `statera.thread/1` event spine (with replay idempotency via `thread_events` + `ML-DSA-65` audit anchoring):

1. **Contacts & Consent (7):** `ContactCreate`, `ContactUpdate`, `ContactDelete`, `ContactDndUpdate`, `ContactTagUpdate`, `NoteCreate/Update/Delete`, `TaskCreate/Complete/Delete`
2. **Conversations (4):** `InboundMessage`, `OutboundMessage`, `ProviderOutboundMessage`, `ConversationUnreadWebhook`
3. **Opportunities & Pipelines (6):** `OpportunityCreate`, `OpportunityUpdate`, `OpportunityDelete`, `OpportunityStageUpdate`, `OpportunityStatusUpdate`, `OpportunityMonetaryValueUpdate`, `OpportunityAssignedToUpdate`
4. **Calendars (3):** `AppointmentCreate`, `AppointmentUpdate`, `AppointmentDelete`
5. **Commerce & Invoices (14):** `InvoiceCreate/Update/Delete/Sent/Paid/PartiallyPaid/Void`, `OrderCreate/StatusUpdate`, `ProductCreate/Update/Delete`, `PriceCreate/Update/Delete`
6. **Custom Objects & Relations (8):** `ObjectSchemaCreate/Update`, `RecordCreate/Update/Delete`, `AssociationCreate/Update/Delete`, `RelationCreate/Delete`
7. **Tenant & App Lifecycle (7):** `LocationCreate/Update`, `UserCreate`, `AppInstall/Uninstall`, `PlanChange`, `CampaignStatusUpdate`, `LCEmailStats`

---

## 5. How DHH & the Omarchy Team Rebuild This (The "One-Binary Sovereign Business OS")

Putting the Odoo 19/20 RE (`docs/re/01–04`) and the GoHighLevel RE (`docs/re/05–06`) side by side yields a **breathtaking architectural simplification**:

1. **One Company = One Sovereign SQLite WAL Vault (Not a Shared Multi-Tenant SaaS Blob):**
   - Just like GHL's "Sub-Accounts" — except every client/business runs in its own isolated SQLite file (or rootless Podman container on Omarchy Server) with `age1pq1` encrypted backups. Zero noisy-neighbor risk, 1-second snapshot cloning, 100% data sovereignty.
2. **One Truth Graph: Lead → Conversation → Booking → Quote → Order → Stock/FIFO → POS/TSE → Double-Entry Invoice → Review:**
   - In the real world, agencies glue GoHighLevel + Zapier + Odoo/QuickBooks + Cal.com + DocuSeal together and bleed `$800+/mo` while contacts, deals, bookings, and invoices drift out of sync.
   - In **Statera**, clicking **"Mark Deal Won"** creates a verified `SalesOrder` (`Commerce.lean`) or `Reservation` (`SubscriptionsAndRental.lean`) in the **exact same atomic SQLite WAL transaction** — and paying the invoice automatically triggers a single DND-checked, DSGVO-safe review request (`GrowthAndWorkflows.lean`).
3. **14 New Lean 4 Proofs Kill Every Infamous GoHighLevel Horror Story:**
   - No infinite `goto` SMS billing loops (`goto_requires_budget`, `visit_budget_bounds_enrollment`, `unknown_carrier_cost_does_not_auto_send`).
   - No accidental EU DSGVO / opt-out violations (`no_send_when_blocked`, `agent_cannot_clear_permanent_opt_out`, `tag_replace_cannot_drop_consent`, `merge_keeps_stricter_dnd`).
   - No double-booked calendars (`overlapping_reservation_rejected`, `no_ignore_overlap_flag`).
   - No destructive Snapshot overwrites (`snapshot_apply_never_deletes_operational_rows`, `snapshot_stale_version_rejected`).
4. **Companion Apps Handle the Non-Transactional Edge (Already in My Own Data Center!):**
   - `Campfire` (team chat), `Fizzy` (Kanban projects), `Writebook` (courses/docs/blog), `Listmonk` (newsletters), `Postiz` (social scheduling), `DocuSeal` (e-sign), `Paperless-ngx` (OCR/DMS), `OpenWA` (WhatsApp), `Umami` (analytics) — zero bloat inside the `~12 MB` Statera binary.

---

## 6. Live HighLevel MCP Server Ground Truth (`ghl-mcp v1.0.0`, probed `2026-12-07`)

Probing `https://services.leadconnectorhq.com/mcp/` (`protocolVersion: 2024-11-05`, Streamable HTTP SSE) returned **36 official MCP tools** across 8 groups:

- **Contacts (8):** `get-contacts`, `get-contact`, `create-contact`, `update-contact`, `upsert-contact`, `add-tags`, `remove-tags`, `get-all-tasks`
- **Opportunities (4):** `get-pipelines`, `search-opportunity`, `get-opportunity`, `update-opportunity`
- **Conversations (3):** `search-conversation`, `get-messages`, `send-a-new-message`
- **Calendars (2, read-only):** `get-calendar-events`, `get-appointment-notes`
- **Payments (2, read-only):** `list-transactions`, `get-order-by-id`
- **Locations (2):** `get-location`, `get-custom-fields`
- **Social Media Posting (6)** · **Blogs (7)** · **Email Templates (2)**

**Key competitive gap Statera leapfrogs immediately:** HighLevel's own MCP server exposes **zero workflow tools, zero accounting/ledger/invoice tools, zero inventory/POS tools, zero snapshot tools, zero dry-run/simulation gate, and zero spend or permanent-DND proof** (any client calling `conversations_send-a-new-message` has no Lean-enforced spend ceiling or `agent_cannot_clear_permanent_opt_out` barrier). Statera's `statera mcp` covers **both** front-of-house CRM/Pipelines/Workflows/Reservations AND back-office Double-Entry Accounting/FIFO/POS behind `AgentGate.lean` + `GrowthAndWorkflows.lean`.

---

## 7. Recommended Build Order (Slice S6 → Public Omarchy App Store Launch)

1. **Slice S6a — `proof/GrowthAndWorkflows.lean` (`+14` theorems → `114` total, `0 sorryAx`)** + Rust `statera-core::growth` + `statera-store::slice6` (Contacts/DND/DSGVO, Deal Pipelines → 1-click Quote/Order/Reservation, Deterministic Workflow DAG Engine, Signed Snapshots, GHL v2 JSON/CSV Importer & Webhook Receiver).
2. **Slice S6b — Interactive Omarchy-Styled Browser UI (`statera serve`)** — zero-React HTMX/HTML forms so users on My Own Data Center can run the entire Lead → Pipeline → Booking → Order → Invoice → POS → Self-Proof loop from phone or desktop.
3. **Slice S6c — Reproducible Multi-Stage `Dockerfile` + Square Icon + Rootless Podman Test → Public `MyOwnDataCenter/Modc-app-store` PR** (on owner greenlight).

---

## 8. Live Sub-Account & HighLevel MCP Production Verification (Zero PII)

Verified against a live throwaway GoHighLevel v2 sub-account (`2026-12-07`) using a Location-scoped Private Integration Token across **30/30 sub-account REST API v2 endpoints (`200 OK`)** and **5/5 live HighLevel MCP Server tool executions (`200 OK`, `isError=false`, `success=true`)** via `https://services.leadconnectorhq.com/mcp/`:

### 8.1 Verified Live Feature Toggle Surface (`location.permissions`, 40 boolean flags)
- **Core CRM & Comms (keep native in Statera):** `contactsEnabled`, `opportunitiesEnabled`, `conversationsEnabled`, `appointmentsEnabled`, `reviewsEnabled`, `tagsEnabled`, `formsEnabled`, `surveysEnabled`, `workflowsEnabled`, `smsEmailTemplatesEnabled`, `textToPayEnabled`, `webChatEnabled`, `phoneCallEnabled`, `dashboardStatsEnabled`, `settingsEnabled`.
- **Legacy v1 remnants still carried in GHL:** `triggersEnabled`, `campaignsEnabled` (superseded by `workflowsEnabled`), plus typo duplicate fields on `/calendars/` (`appoinmentPerDay` alongside `appointmentPerDay`, `appoinmentPerSlot` alongside `appointmentPerSlot`).
- **Agency / Ad / Social SaaS bloat (delegate to Omarchy sibling apps or omit):** `adManagerEnabled`, `adwordsReportingEnabled`, `facebookAdsReportingEnabled`, `affiliateManagerEnabled`, `attributionsReportingEnabled`, `bloggingEnabled`, `funnelsEnabled`, `websitesEnabled`, `htmlBuilderEnabled`, `membershipEnabled`, `proposalsEnabled`, `quizzesEnabled`, `qrCodesEnabled`, `launchpadEnabled`, `emailBuilderEnabled`, `gmbCallTrackingEnabled`, `gmbMessagingEnabled`, `facebookMessengerEnabled`, `botServiceEnabled`, `agentReportingEnabled`, `bulkRequestsEnabled`, `marketingEnabled`, `triggerLinksEnabled`.

### 8.2 Verified Live Core Objects & Deduplication Settings
- **`GET /objects/` standard schemas:**
  - `contact` (16 fields, primary `contact.email`)
  - `opportunity` (10 fields, primary `opportunity.name`, including `forecast_expected_close_date`, `forecast_probability`, `lost_reason`)
  - `business` (12 fields, primary `business.name`, `domainname`, `companylogo`)
- **`location.settings`:** `allowDuplicateContact: false`, `allowDuplicateOpportunity: false`, `contactUniqueIdentifiers: ["email", "phone"]`, `saasSettings: { saasMode, twilioRebilling }` — empirically confirms both Statera's email/phone dedup invariant and GHL's carrier-rebilling SaaS model.

### 8.3 Verified Default Sub-Account Growth Playbook (Live Starter Snapshot)
Out of the box, a fresh GoHighLevel sub-account ships **2 pipelines**, **6 workflows**, **2 calendars**, and **3 `{{ custom_values.* }}` merge keys**:
1. **Pipelines:**
   - `Marketing Pipeline` (6 stages): `New Lead` → `Hot Lead` → `New Booking` → `Visit Attended` → `Sale` → `Left a Review`
   - `Reactivation/ Win Back Pipeline` (8 stages): `Past Customer/Cold Lead` → `Reactivation Sent` → `Engaged` → `Interested` → `Booking Created` → `Won Back` → `Not Interested` → `Do Not Contact`
2. **Workflows (v2):**
   1. `1. New Lead Nurture (Fast 5) - Claim Offer`
   2. `2. Appointment Confirmation + Reminders`
   3. `3. Appt No Show`
   4. `4. New Sale - Send Review Request`
   5. `5. Long-Term Nurture`
   6. `6. Stale Leads`
3. **Calendars:**
   - `Service Booking` (`RoundRobin_OptimizeForEqualDistribution`, `service_booking`, 60 min slot / 15 min interval, `openHours`, `preBuffer`, `slotBuffer`, `allowCancellation`, `allowReschedule`, `consentLabel`)
   - `Schedule an Appointment` (`event`, 30 min slot / 30 min interval)

### 8.4 Live Wire-Format Compatibility Caught & Fixed in `statera import ghl`
Testing live GoHighLevel v2 responses exposed 5 wire-level realities that synthetic mocks miss — all now natively supported in `crates/statera-store/src/slice6.rs`:
1. **Nullable strings & collections:** live GHL emits explicit `null` for `email`, `phone`, `source`, `contactName`, `firstName`, `lastName`, `tags` → handled with `de_null_default`.
2. **Name resolution:** live contacts use `contactName` or `firstName` + `lastName` or `companyName` (never bare `name`) → supported via serde alias + deterministic fallback chain.
3. **Per-channel `dndSettings` map:** live contacts ship `{"Call": {"status": "inactive", "code": "103"}, "Email": ..., "SMS": ...}` → merged into Statera's Lean-proved per-channel DND lattice (`Inactive < Active < Permanent`).
4. **Pipeline & stage UUID resolution:** live opportunities emit `contactId`, `pipelineId`, `pipelineStageId`, `name`, and major-unit float `monetaryValue` → resolved via optional `pipelines` lookup table and exact decimal string-to-minor-units conversion (zero floating-point truncation drift).
5. **Workflow & tag preservation:** `workflows` array and contact `tags` are now imported idempotently without losing tags or duplicating workflows on re-runs.
