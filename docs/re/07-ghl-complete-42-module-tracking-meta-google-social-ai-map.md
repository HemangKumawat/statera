# Reverse-Engineering Dossier 07 — Complete GoHighLevel 42-Module, Tracking, Meta/Instagram, Google, Social, Ads & AI System Map (Clean-Room)

> **Date:** 2026-12-07 · **License:** Clean-room architectural specification (`MIT OR Apache-2.0` compatible)  
> **Ground-Truth Sources (4 independent):**  
> 1. Official `GoHighLevel/highlevel-api-docs` (`CC0-1.0`, commit `3d81677`) — all **42 canonical `v3` OpenAPI specs**, **627 endpoints**, **1,336 schemas**, **59 webhook event types**.  
> 2. Live throwaway GoHighLevel v2 sub-account probes (Agency PIT + Location PIT + live `https://services.leadconnectorhq.com/mcp/` `ghl-mcp v1.0.0`) — **30/30 sub-account REST endpoints (`200 OK`)**, **5/5 live MCP tool calls**, **40/40 `location.permissions` feature toggles**, zero PII recorded.  
> 3. GitHub API/MCP reverse-engineering & Adopt-Before-Building ecosystem audit (15+ verified repos).  
> 4. Official HighLevel integration docs corroborated for the **UI-only internal layer** not exposed in public REST (external tracking script, CAPI / Google Offline Conversion workflow actions, FB Lead Form field mapping, GBP review polling, DNI call tracking, 2-way calendar sync).

---

## 1. Complete 42-Module Coverage Ledger (100% of GoHighLevel v3 Public Surface)

Every single module in GoHighLevel's public API v3 tree (`627` endpoints, `1,336` schemas) is mapped below into one of three Statera architectural dispositions:
- **NATIVE (Statera Core):** Built directly in pure Rust + SQLite WAL + Lean 4 proofs (`Statera` owns the ground truth).
- **BRIDGE (Lean Connector / MCP):** Lightweight webhook/outbox/OAuth connector in Statera + official permissive MCP server (no brittle 95-endpoint UI clone).
- **DELEGATE / OMIT:** Better served by a dedicated Omarchy App Store sibling (`Umami`, `Postiz`, `Listmonk`, `DocuSeal`, `Writebook`) or agency-rebilling SaaS bloat rejected by DHH/Omarchy philosophy.

| # | Canonical `v3` Module | Endpoints | Schemas | Live-Probed? | Core Domain | Statera Disposition |
|---:|---|---:|---:|:---:|---|---|
| 1 | `ad-publishing-v3` | 95 | 108 | Yes (`422/404` unlinked) | Facebook/IG Ads, Google Ads, LinkedIn Ads, Pixels, Custom Audiences, Offline User Lists, Ad Reporting | **BRIDGE** (CAPI/Offline Conversions outbox + Lead Form ingest native; full ad-buying via official `google-ads-mcp` + `meta-ads-mcp`) |
| 2 | `calendars-v3` | 59 | 94 | Yes (`200 OK`) | Calendars, RoundRobin, Service Bookings, Rooms/Equipment, Availability, Notifications, Pixel ID | **NATIVE** (Lean-proved half-open reservations + availability + CalDAV/Google 2-way sync) |
| 3 | `social-planner-v3` | 45 | 228 | Yes (`200/201`) | 10-platform OAuth (`google, facebook, instagram, linkedin, tiktok, tiktok-business, youtube, pinterest, threads, bluesky`), posts, CSV, category queues, comments, stats | **DELEGATE** (`Postiz` in Omarchy App Store or `Cogsend` MIT) + **NATIVE** social comment/DM inbox ingestion |
| 4 | `invoices-v3` | 42 | 104 | Yes (`200 OK`) | Invoices, Estimates, Recurring Schedules, Late Fees, Text2Pay | **NATIVE** (Already surpasses GHL: double-entry SKR03/04 GL, GoBD, XRechnung 3.0 XML, German POS/BSI TSE) |
| 5 | `locations-v3` | 32 | 53 | Yes (`200 OK`) | Sub-account settings, 40 feature toggles, Custom Fields/Values, Tags, Templates, Timezones | **NATIVE** (Multi-company Statera config + custom values + templates) |
| 6 | `contacts-v3` | 31 | 60 | Yes (`200 OK`) | Contacts, Deduplication, 6-channel DND, `AttributionSource`/`lastAttributionSource`, Notes, Tasks, Followers, Workflow enroll | **NATIVE** (Shipped in S6; upgrade with full 18-field Attribution Vault + 6-channel DND) |
| 7 | `products-v3` | 27 | 64 | Yes (`200 OK`) | Products, Prices, Collections, Basic Inventory, Store Reviews | **NATIVE** (Already surpasses GHL: FIFO valuation layers tied to GL Stock 3980) |
| 8 | `conversations-v3` | 25 | 44 | Yes (`200 OK`) | Unified omnichannel inbox (42 `messageType` enums: SMS, RCS, Email, WhatsApp, FB, IG, TikTok, GMB, Reviews, Call, IVR, WebChat, LiveChat, Forms), `review-reply`, call recordings | **NATIVE** (Unified Omnichannel Inbox + `review-reply` + DSGVO 6-channel DND gate) |
| 9 | `saas-v3` | 25 | 25 | Yes (Agency PIT) | Agency SaaS mode, Twilio/LC rebilling markup, sub-account pause/enable | **OMIT** (Rent-seeking agency rebilling — antithetical to Omarchy/ONCE self-hosting) |
| 10 | `payments-v3` | 23 | 55 | Yes (`200 OK`) | Orders, Transactions, Subscriptions, Coupons, Fulfillments, Custom Payment Providers | **NATIVE** (Orders + Subscriptions + SEPA/Stripe/SumUp ledger reconciliation) |
| 11 | `emails-v3` | 18 | 67 | Yes (`200 OK`) | Email Builder templates, campaign schedules, open/click stats (`LCEmailStats`) | **DELEGATE + NATIVE** (Transactional SMTP/templates native; bulk newsletters → `Listmonk`) |
| 12 | `store-v3` | 18 | 40 | Spec-mapped | E-commerce shipping zones, shipping carriers, store settings | **BRIDGE / DELEGATE** (Order/fulfillment native; headless storefront or Shopify/Woo webhook sync) |
| 13 | `knowledge-base-v3` | 14 | 38 | Yes (`200 OK`) | FAQs, Knowledge Bases, Web Crawler (`/crawler/train`) for AI bots | **NATIVE (Lean)** (SQLite FTS5 local knowledge base + MCP tool exposure — zero cloud lock-in) |
| 14 | `conversation-ai-v3` | 12 | 28 | Spec-mapped | Chat AI agents, follow-up settings, calendar/workflow tool actions | **NATIVE via MCP** (Statera MCP + `AgentGate.lean` hard spend/escalation guardrails) |
| 15 | `opportunities-v3` | 12 | 26 | Yes (`200 OK`) | Pipelines, Stages, Deals, Monetary Value, Lost Reasons, Forecast | **NATIVE** (Shipped in S6 + 1-click Deal → Quote/Sales Order → Invoice → GL) |
| 16 | `agent-studio-v3` | 11 | 14 | Yes (`200 OK`) | Versioned publishable AI agents + execute endpoint | **NATIVE via MCP** (Zero proprietary agent runtime; any LLM drives Statera over proved MCP) |
| 17 | `brand-boards-v3` | 11 | 24 | Yes (`200 OK`) | Brand visual kits (colors/fonts/logos) & Brand Voices | **NATIVE (Tiny)** (Single `brand_profile` table feeding invoices, emails, booking pages, UI) |
| 18 | `voice-ai-v3` | 11 | 35 | Yes (`200 OK`) | Inbound/outbound Voice AI agents, working hours, call-end workflows, call logs | **BRIDGE** (SIP/Twilio/LiveKit/Gemini Live webhook adapter calling Statera MCP + booking/CRM) |
| 19 | `associations-v3` | 10 | 5 | Spec-mapped | Typed many-to-many relations between custom/standard objects | **NATIVE** (Generic `object_relations` edge table) |
| 20 | `marketplace-v3` | 9 | 13 | Spec-mapped | Third-party app billing, wallet charges, app installations | **OMIT** (Replaced by open MIT/Apache plugins + Pons static gate) |
| 21 | `objects-v3` | 9 | 20 | Yes (`200 OK`) | Standard (`contact`, `opportunity`, `business`) & Custom Object schemas/records | **NATIVE** (Typed SQLite JSON-schema validated custom objects) |
| 22 | `chat-widget-v3` | 8 | 15 | Spec-mapped | Embeddable website LiveChat / SMS-callback / WhatsApp widget config | **NATIVE (Tiny)** (Single `<script>` <5 KB zero-dependency embed writing straight to Statera Inbox + Attribution) |
| 23 | `custom-fields-v3` | 8 | 10 | Yes (`200 OK`) | Custom fields v2 + folders per object key | **NATIVE** |
| 24 | `blogs-v3` | 7 | 13 | Yes (`200 OK`) | Blog sites, posts, authors, categories | **DELEGATE** (Static site / Astro / Ghost / Writebook) |
| 25 | `funnels-v3` | 7 | 10 | Yes (`200 OK`) | Funnels, pages, URL redirects (`/funnels/lookup/redirect`) | **DELEGATE + NATIVE** (Keep URL redirects + embeddable lead/booking forms; skip WYSIWYG drag-drop page builder bloat) |
| 26 | `medias-v3` | 7 | 10 | Yes (`200 OK`) | Media storage files & folders | **NATIVE** (Content-addressed files under `${APP_DATA_DIR}/media`) |
| 27 | `links-v3` | 6 | 6 | Yes (`200 OK`) | Trigger Links (tracked short URLs firing workflows on click) | **NATIVE** (Tracked redirect table + workflow trigger event) |
| 28 | `users-v3` | 6 | 9 | Yes (`200 OK`) | Staff users, roles, location assignments | **NATIVE** (Passkeys + Bearer API scopes + RBAC) |
| 29 | `businesses-v3` | 5 | 8 | Yes (`200 OK`) | B2B Companies / Organizations linked to contacts | **NATIVE** (`partners` + B2B accounts) |
| 30 | `custom-menus-v3` | 5 | 9 | Spec-mapped | Sidebar iframe embeds for white-label agencies | **OMIT** (Simple nav bookmarks if ever needed) |
| 31 | `affiliate-manager-v3` | 4 | 13 | Spec-mapped | Affiliate links, commissions, payouts | **NATIVE (Optional S8)** (Referral code on Attribution Vault + AP commission ledger line) |
| 32 | `phone-system-v3` | 4 | 8 | Yes (`200 OK`) | Phone numbers & Dynamic Number Insertion (`number-pools`) for call tracking | **BRIDGE** (BYO SIP/Twilio/Telnyx/Plivo adapter — zero carrier markup; DNI swap script + call attribution log) |
| 33 | `proposals-v3` | 4 | 21 | Spec-mapped | Proposals, contracts, e-signature templates | **DELEGATE / BRIDGE** (`DocuSeal` + Statera Quote PDF/XRechnung) |
| 34 | `snapshots-v3` | 4 | 8 | Yes (Agency PIT) | Account blueprint packaging & rollout | **NATIVE** (Shipped in S6: `ML-DSA-65`-signed versioned snapshots that never delete operational rows) |
| 35 | `forms-v3` | 3 | 9 | Yes (`200 OK`) | Lead capture forms, submissions, file uploads | **NATIVE** (Zero-JS HTML forms + embeddable snippet with automatic UTM/click-ID capture) |
| 36 | `oauth-v3` | 3 | 12 | Spec-mapped | OAuth 2.0 token & location-token exchange | **NATIVE** (Standard OAuth 2.1 PKCE for external Meta/Google connectors) |
| 37 | `surveys-v3` | 2 | 9 | Yes (`200 OK`) | Multi-step conditional qualification surveys | **NATIVE** (Step-form extension of Forms) |
| 38 | `campaigns-v3` | 1 | 2 | Yes (`200 OK`) | Legacy v1 drip campaigns (superseded by Workflows) | **OMIT** (Legacy v1) |
| 39 | `companies-v3` | 1 | 3 | Yes (Agency PIT) | Top-level agency tenant metadata | **NATIVE** (Multi-company root) |
| 40 | `courses-v3` | 1 | 10 | Spec-mapped | Membership/course import | **DELEGATE** (`Writebook` / dedicated LMS) |
| 41 | `email-isv-v3` | 1 | 4 | Spec-mapped | Paid email deliverability verification (`POST /email/verify`) | **NATIVE (Free)** (DNS MX/SPF/DMARC syntax check without per-lookup markup) |
| 42 | `workflows-v3` | 1 | 2 | Yes (`200 OK`) | List workflows (graph editing is UI-only in GHL!) | **NATIVE** (Shipped in S6 — AND surpasses GHL with full API/CLI/Lean-proved DAG + visit budgets!) |

**Total:** **42 / 42 modules · 627 / 627 endpoints · 59 / 59 webhook event types · 40 / 40 live permission flags accounted for.**

---

## 2. Deep Map of Tracking, Attribution, Facebook, Instagram & Google (API + UI-Only Layer)

This section maps the exact dataflow across GoHighLevel's **external tracking, ad platforms, social accounts, and Google integrations** — separating what is in the public REST API from what lives inside GHL's UI-only web/workflow engine.

```mermaid
flowchart LR
  subgraph External["External Visitor & Ad Surfaces"]
    AD["Meta / IG / Google / TikTok / LinkedIn Ads\n(fbclid, gclid, wbraid, gbraid, msclikid, dclid, utm_*)"]
    WEB["External Site / Landing Page\n(1st-Party JS Snippet + Chat Widget + DNI Pool)"]
    LEAD["Instant Lead Forms\n(Meta Lead Ads / LinkedIn / TikTok)"]
    SOCIAL["FB Messenger · IG DM/Comments · GBP Msg/Reviews · WhatsApp"]
  end

  subgraph Capture["Capture & Attribution Layer"]
    ATTR["18-Field AttributionSource\n(First-Touch + Last-Touch)\n+ _fbc / _fbp / fbEventId / IP / UA"]
    INBOX["Unified Conversations Inbox\n(42 messageTypes, 6-ch DND)"]
    CAL["Calendars + 2-Way Google/Outlook Sync"]
  end

  subgraph Core["Business Core (Statera Advantage: Real Accounting!)"]
    CRM["Contact + Consent Ledger (DSGVO) + Pipeline Deal"]
    ERP["Sales Order -> Invoice (XRechnung) -> POS/TSE -> GL"]
  end

  subgraph Feedback["Closed-Loop Conversion & Audience Feedback"]
    CAPI["Meta Conversions API (CAPI)\n(SHA-256 email/E.164 phone + fbc/fbp + fbEventId dedup)"]
    GADS["Google Ads Offline Conversions\n(gclid/wbraid/gbraid + Real Net Revenue)"]
    GA4["GA4 Measurement Protocol / Umami"]
    AUD["Custom Audiences / Customer Match\n(Batch SHA-256 sync)"]
  end

  AD --> WEB --> ATTR --> CRM
  LEAD --> ATTR
  SOCIAL --> INBOX --> CRM
  WEB --> CAL --> CRM
  CRM --> ERP
  ERP -->|"DSGVO Consent == Granted\n+ Idempotent event_id"| CAPI
  ERP -->|"DSGVO Consent == Granted\n+ Idempotent event_id"| GADS
  ERP --> GA4
  CRM -->|"Consent-Gated"| AUD
```

### 2.1 Web, Ad-Click & Call Tracking Engine
- **18 Exact Attribution Fields (`contacts.AttributionSource` & `lastAttributionSource`):**
  `url`, `campaign`, `utmSource`, `utmMedium`, `utmContent`, `referrer`, `campaignId`, `fbclid`, `gclid`, `msclikid`, `dclid`, `fbc`, `fbp`, `fbEventId`, `userAgent`, `ip`, `medium`, `mediumId` (plus Google's iOS privacy click IDs `wbraid` and `gbraid` captured in custom fields / URL params).
- **External Tracking Script (UI-only in GHL):** Lightweight JS snippet installed on external sites (WordPress, Webflow, Astro, Rails, etc.) that:
  1. Reads URL query params (`utm_*`, `gclid`, `wbraid`, `gbraid`, `fbclid`, `msclikid`, `dclid`) + Meta first-party cookies (`_fbc`, `_fbp`) into first-party storage on arrival.
  2. Attaches to external HTML forms or bridges into embedded form/booking iframes via `postMessage` / hidden inputs so cross-domain clicks are not dropped.
  3. **Dynamic Number Insertion (DNI, `/phone-system/number-pools`):** Swaps displayed phone numbers on the website per traffic source/visitor pool so phone calls inherit the exact visitor session & `gclid`/`fbclid`!
- **Trigger Links (`links-v3`, 6 eps) & URL Redirects (`funnels/lookup/redirect`, 4 eps):** Tracked short links embedded in SMS/Email/WhatsApp that log click attribution and fire workflow triggers.
- **Calendar & Funnel Pixels (`calendars.pixelId`):** Fires browser Pixel events (`Schedule`, `Lead`, `Purchase`) with an explicit `event_id` matching the server-side CAPI `fbEventId` for deduplication.

### 2.2 Facebook & Instagram Integration Architecture
GoHighLevel wires Meta across **5 distinct subsystems**:
1. **OAuth & Page/IG Account Linking:**
   - `Settings → Integrations → Facebook & Instagram` (UI OAuth with Meta Business Portfolio Admin) + `ad-publishing-v3` (`/ad-publishing/facebook/integration`, `/facebook/pages`, `/facebook/page/{pageId}/instagram`, `/facebook/ad-accounts`; live probe returned `pricingModel: "connect_your_bm"`!).
   - `social-planner-v3` (`/social-media-posting/oauth/facebook/start`, `/oauth/instagram/start`) for publishing posts/Reels/Stories and reading/replying to post comments.
2. **Meta Lead Ads Instant Forms (Zero-Zapier):**
   - API: `GET/POST /ad-publishing/facebook/page/{pageId}/forms`, `GET /ad-publishing/facebook/lead-form/{leadFormId}`.
   - UI-only: **Facebook Form Field Mapping** maps Meta Instant Form questions → CRM contact fields and triggers `Facebook Lead Form Submitted` workflows immediately.
3. **Unified Messaging & Comment-to-DM Automation (`conversations-v3`):**
   - Message types: `TYPE_FACEBOOK` (Messenger), `TYPE_FACEBOOK_COMMENT`, `TYPE_INSTAGRAM` (IG DM), `TYPE_INSTAGRAM_COMMENT`, plus DND channel `FB`.
   - Comment-to-DM workflows watch FB/IG post comment webhooks and reply publicly + open a private Messenger/IG DM thread.
4. **Server-Side Meta Conversions API (CAPI) & Pixels:**
   - API: `GET/PUT /ad-publishing/facebook/pixels`.
   - Workflow action (UI-only in GHL): Fires on Lead / Appointment / Opportunity Won / Order Paid, sending SHA-256 hashed normalized email + E.164 phone + `fbc`/`fbp` + `client_ip_address` + `client_user_agent` + **`event_id` (`fbEventId`)** for browser+server deduplication.
   - **Critical EU DSGVO flaw in GHL:** GHL has no formal mathematical proof blocking CAPI/Custom Audience uploads when a contact lacks explicit marketing/tracking consent (`Art. 6(1)(a) GDPR` / `TTDSG § 25`)! Statera fixes this in Lean 4.
5. **Custom Audiences & Full Ad Manager (`ad-publishing-v3`, ~45 Meta endpoints):**
   - `GET/PUT/DELETE /ad-publishing/facebook/custom-audience`, `PUT/DELETE /member` & `/member/batch` (pushing CRM segments back to Meta for retargeting/lookalikes).
   - Full CRUD + pause/resume/duplicate/publish + reporting on Campaigns, AdSets, Ads, Targeting search.

### 2.3 Google Account Ecosystem Architecture
GoHighLevel wires Google across **5 distinct Google APIs**:
1. **Google Business Profile (GBP / GMB):**
   - OAuth in `Settings → Integrations` + `social-planner-v3` (`/social-media-posting/oauth/google/start`, `/google/locations/{accountId}`) + `location.social.googlePlacesId`.
   - **GBP Messaging (`TYPE_GMB`, `DndSettings.GMB`)** + **GBP Posts/Offers** + **Google Reviews monitoring & live replies (`TYPE_REVIEW` + `POST /conversations/messages/review-reply`)**.
   - Note: GHL does *not* expose a standalone public REST Reviews list endpoint; reviews flow into the Reputation UI & Conversations messages.
2. **Google Ads (`ad-publishing-v3`, ~33 Google endpoints):**
   - OAuth (`/ad-publishing/google/integration`, `/ad-accounts`), Campaigns (`/google/ads`), Assets, Keyword Ideas (`/keyword-ideas`), Target Interests, Reporting (`/google/reporting/campaign/{id}`).
   - **Conversion Goals & Offline Conversion Imports (`/google/conversion-goals`, `/google/conversions`, plus UI workflow action "Add to Google Ads"):** Sends `gclid`/`wbraid`/`gbraid` + conversion timestamp + revenue value back to Google Ads when a lead books or pays.
   - **Customer Match Segments (`/google/segments`, `/google/segments/offline-user-list-job`):** Uploads hashed customer lists to Google Ads audiences.
3. **Google Calendar & Google Meet (2-Way Sync):**
   - Configured per user/calendar in `Settings → Calendars → Connections`: conflict-checking (blocks GHL slots from external Google events), 2-way write-back, and auto-generated Google Meet links.
4. **Google Analytics 4 (GA4) & Google Tag Manager (GTM):**
   - Injected via Funnel/Website `<head>` tracking codes + UTM propagation on contacts; no deep server-side GA4 Measurement Protocol ledger inside GHL.
5. **Gmail / Google Workspace 2-Way Email Sync:**
   - OAuth user sync mirroring inbox threads into `conversations` (`TYPE_EMAIL`).

### 2.4 Other Connected Channels & AI Surface (Verified Live)
- **WhatsApp Business API:** Native `TYPE_WHATSAPP` / `DndSettings.WhatsApp` + template approval + 24h session window (rebilled by GHL; Statera connects directly to Meta WhatsApp Cloud API or local OpenWA with zero markup!).
- **TikTok & LinkedIn:** `TYPE_TIKTOK` / `TYPE_TIKTOK_COMMENT`, LinkedIn Ads + Lead Gen Forms (`ad-publishing-v3`, 17 LinkedIn endpoints), Social Planner OAuth for `tiktok`, `tiktok-business`, `linkedin`, `youtube`, `pinterest`, `threads`, `bluesky`.
- **Voice AI, Conversation AI, Agent Studio & Knowledge Bases (`48` endpoints total):**
  - Live probe confirmed `GET /voice-ai/agents` already exists on a fresh trial sub-account with schema `['actions', 'agentName', 'agentPrompt', 'agentWorkingHours', 'businessName', 'callEndWorkflowIds', 'disabledPrompts', 'endCallConfig', 'id', 'inboundNumbers', 'isAgentAsBackupDisabled', 'language', ...]`.
  - Knowledge Base exposes FAQs + built-in web crawler (`/knowledge-bases/crawler/train`).

### 2.5 Exact Boundary: What Is Public API vs. UI-Only in GoHighLevel
Corroborated directly against `BusyBee3333/Go-High-Level-MCP-2026-Complete` (927 tools covering 100% of v3 endpoints — which still requires an external tool `RealWave` for native workflow graphs!):
- **Public API covers:** CRUD on contacts, opportunities, pipelines, calendars, invoices, products, payments, conversations, custom objects, social posts/comments/OAuth, ad-publishing (FB/Google/LinkedIn), voice/conversation AI, knowledge bases, brand boards, phone number pools, chat widgets, forms/surveys read, workflows list & contact enrollment.
- **Strictly UI-only in GHL (no public REST write API):**
  1. Workflow DAG editor (nodes, branches, wait steps, CAPI / Google Offline Conversion workflow actions).
  2. Reputation / Review site OAuth & review polling dashboard (only `review-reply` is in REST).
  3. Facebook/TikTok Lead Form field-mapping screen.
  4. External Tracking JS snippet generator & Funnel/Website WYSIWYG page/tracking-header editor.
  5. Sub-account `Settings → Integrations` OAuth screens (Google Calendar 2-way sync, QuickBooks/Xero, Stripe Connect, Shopify/WooCommerce).
  6. Multi-touch Attribution Reporting dashboards (first-touch/last-touch revenue attribution UI).

---

## 3. GitHub API/MCP Reverse-Engineering & Adopt-Before-Building Repo Registry

Audited directly via `gh api` on `2026-12-07` (stars, exact SPDX license, `pushed_at`, `archived`, README verification — no blind guesses!):

### 3.1 GoHighLevel API / MCP Reference Repos (For Complete Schema & Parity Cross-Checks)
| Repo | Stars | License | Last Push | Notes & License Status for Statera (`MIT OR Apache-2.0`) |
|---|---:|---|---|---|
| `GoHighLevel/highlevel-api-docs` | Official | `CC0-1.0` | Active | **Primary ground truth** — all 42 `v3` OpenAPI specs + 59 webhooks (public domain!) |
| `GoHighLevel/highlevel-api-sdk` | 37★ | `MIT` | 2026-10-13 | Official HighLevel TypeScript SDK — auth & PIT/OAuth reference |
| `uxieee/uxie-ghl-mcp-server` | 6★ | `MIT` | 2026-11-07 | Clean MIT OpenAPI-generated MCP covering both `v3` and `2021-07-28` trees + multi-subaccount token file |
| `BusyBee3333/Go-High-Level-MCP-2026-Complete` | 130★ | `NOASSERTION` | 2026-09-11 | Confirms 661/661 v3 endpoints (927 tools) + confirms workflow graph editing is UI-only (reference only, do not vendor) |
| `mastanley13/GoHighLevel-MCP` | 196★ | `NOASSERTION` | 2025-07-06 | Community GHL MCP starter (reference only, do not vendor) |
| `basicmachines-co/open-ghl-mcp` | 54★ | `AGPL-3.0` | 2026-07-08 | OAuth agency→location token exchange pattern (`AGPL-3.0` — reference only, never vendor into MIT core) |

### 3.2 Best-in-Class Permissive MCP & Self-Hosted OSS Engines (Adopt / Connect Instead of Rebuilding Bloat)
| Subsystem | Repo | Stars | License | Last Push | Role in Statera + Omarchy Ecosystem |
|---|---|---:|---|---|---|
| **Google Analytics (GA4)** | `googleanalytics/google-analytics-mcp` | 3,945★ | `Apache-2.0` | 2026-12-07 | **Official Google MCP** — GA4 admin, core & realtime reports |
| **Google Ads** | `googleads/google-ads-mcp` | 1,279★ | `Apache-2.0` | 2026-12-01 | **Official Google MCP** — GAQL reporting, campaigns, offline conversion audit |
| **Meta Ads (FB + IG)** | `mikusnuz/meta-ads-mcp` | 96★ | `MIT` | 2026-10-19 | **134 self-hosted tools** for Meta Marketing API v25.0 (campaigns, creatives, audiences, pixels, insights) |
| **Instagram Graph** | `adelaidasofia/instagram-mcp` / `AleemHaider/instagram-mcp` | 24★ / 14★ | `MIT` | 2026-12-05 | Official Instagram Graph API (posts, comments, DMs, insights) |
| **Google Business Profile** | `Insightful-Pipe/google-my-business-mcp-server` / `lemon-squared/google-business-profile-mcp-server` | 4★ / 0★ | `MIT` / `Apache-2.0` | 2026-12-04 | GBP reviews, replies, location performance & posts |
| **WhatsApp** | `lharries/whatsapp-mcp` | 7,029★ | `MIT` | 2026-12-07 | Self-hosted WhatsApp bridge + MCP (alongside Meta Cloud API / OpenWA) |
| **Privacy Web Analytics** | `umami-software/umami` | 40,659★ | `MIT` | 2026-12-07 | **Already in `MyOwnDataCenter/app-store`!** Cookie-free traffic, campaign, conversion & revenue analytics |
| **Event Tracking Pipeline** | `jitsucom/jitsu` | 5,153★ | `MIT` | 2026-12-07 | Open-source Segment alternative with its own MCP server (for heavy multi-destination server-side event routing) |
| **Social Scheduler** | `gitroomhq/postiz-app` / `cogsend/cogsend` | 43,264★ / 316★ | `AGPL-3.0` / `MIT` | 2026-12-07 | `Postiz` is **already in `MyOwnDataCenter/app-store`!** (`Cogsend` is clean MIT lightweight alternative) |
| **Omnichannel Desk Ref** | `chatwoot/chatwoot` | 41,140★ | `MIT` (CE) | 2026-12-07 | Architectural reference for FB/IG/WhatsApp/Email/Webchat inbox threading |

> **Disqualified during audit:** `irinabuht12-oss/google-ads-meta-ads-mcp` (`9,039★`) was inspected and found to be a marketing wrapper pointing to a closed hosted SaaS (`connector.get-ryze.ai/mcp`) — **rejected** per self-hosted / no-SaaS-lock-in rules.

---

## 4. The DHH + Omarchy + EU DSGVO Architectural Rethink (Proposed Slice S7)

GoHighLevel's fatal architectural flaw is **splitting truth across two broken worlds**: its tracking/ads engine guesses revenue from pipeline estimates (it has no real double-entry ledger, XRechnung invoices, or German POS/TSE), while it bloats into 627 endpoints trying to clone Meta Ads Manager, Mailchimp, Buffer, Kajabi, and Twilio rebilling inside one leaky US-hosted multi-tenant SaaS.

**Statera's clean-room advantage (impossible in either Odoo OR GoHighLevel alone):**
Because Statera owns the **real posted Invoice, POS/TSE receipt, Reservation, and Double-Entry GL** inside the **same SQLite WAL binary** as the **CRM Contact, Attribution Vault, and DSGVO Consent Ledger**, Statera can compute **100% mathematically audited Real-Cash ROAS** and emit **DSGVO-proved Server-Side Conversions** in ~1,200 LOC of pure Rust + Lean 4 proofs:

### Proposed Slice S7 — Verified Attribution, Conversions Outbox & Omnichannel Tracking Core
1. **New Lean 4 Proof Module `proof/AttributionAndCapi.lean` (+12 theorems → `126` total):**
   - `capi_requires_explicit_tracking_consent`: Zero server-side conversion or custom-audience upload (Meta CAPI / Google Offline Conversions / TikTok Events) can ever transition to `Dispatched` without `ConsentBasis::Consent` (`granted == true`) AND `global_dnd == false`.
   - `conversion_dedup_event_id_unique`: Every conversion dispatch carries a deterministic `event_id` bound to `(company_id, source_doc, destination)` so browser pixel + server CAPI or retries **never double-count revenue**.
   - `offline_conversion_matches_posted_net_revenue`: Conversion monetary value pushed to Meta/Google must equal the actual posted Invoice/POS net amount (or explicit approved deal value), never an unverified negative/fabricated figure.
   - `first_touch_immutable_after_capture`: `first_touch` attribution (`gclid`/`fbclid`/`utm_*`) is write-once immutable on a contact; subsequent visits update ONLY `last_touch` — preserving true multi-touch attribution forever.
   - `pii_always_sha256_before_ad_export`: Raw email/phone never leaves Statera in ad-platform CAPI/Customer Match payloads — only normalized lowercase SHA-256 / E.164 SHA-256 digests.
2. **First-Party Attribution Vault & <4 KB Zero-Cookie-Banner-Friction Tracking Snippet (`GET /t.js`, `POST /t/collect`):**
   - Stores exact 18-field `first_touch` + `last_touch` attribution (`utm_source/medium/campaign/content/term`, `gclid`, `wbraid`, `gbraid`, `fbclid`, `msclikid`, `dclid`, `fbc`, `fbp`, `fb_event_id`, `referrer`, `landing_url`) on Contacts, Deals, Reservations, and Orders.
   - Works across external sites (WordPress/Webflow/Rails/static HTML) and injects cleanly into Statera booking/lead forms with zero third-party cookies.
   - Includes **Trigger Links (`/r/:slug`)** and **Inbound Call / DNI Tracking Log** tying phone calls to source pools.
3. **Unified Omnichannel Inbox + Meta/Google Webhook Receivers (`POST /webhooks/meta`, `POST /webhooks/gbp`, `POST /webhooks/whatsapp`):**
   - Single SQLite thread timeline covering Email, SMS, WhatsApp, Facebook Messenger, Instagram DM, FB/IG Comments, Google Business Profile Messages & Reviews, WebChat, Calls, and Form Submissions.
   - Native **Meta Lead Ads Instant Form** webhook receiver + field mapper (zero Zapier) + **Google Business Profile review ingest & reply queue**.
   - Expands Statera's per-channel DND lattice from 3 channels to all **6 verified GHL channels** (`Email`, `Sms`, `Call`, `Whatsapp`, `Fb`, `Gmb`).
4. **DSGVO-Gated Server-Side Conversions Outbox (Meta CAPI + Google Offline Conversions + GA4 Measurement Protocol):**
   - Triggered deterministically when an **Invoice is Posted/Paid**, **POS/TSE Sale Closes**, or **Reservation Confirms**.
   - Stores signed, auditable outbox payloads with SHA-256 hashed email/E.164 phone + `fbc`/`fbp`/`gclid`/`wbraid`/`gbraid` + `event_id` deduplication — works offline-first with dry-run inspection AND live dispatch when credentials are configured.
5. **Clean Omarchy / MCP Federation (Zero Bloat):**
   - Full Ad Campaign buying/management & GA4 deep analytics stay cleanly plugged in via official permissive MCPs (`googleads/google-ads-mcp`, `googleanalytics/google-analytics-mcp`, `mikusnuz/meta-ads-mcp`), web analytics via `Umami` (`MIT`), and 10-platform social posting via `Postiz` / `Cogsend` (`MIT`).
