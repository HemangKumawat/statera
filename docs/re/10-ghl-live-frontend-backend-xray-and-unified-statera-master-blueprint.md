# Reverse-Engineering Dossier 10 — Live GoHighLevel Frontend/Backend X-Ray & Unified Statera Master Blueprint (Odoo + GHL + Open Banking + Open Security + Stark Varg)

> **Date:** 2026-12-08 · **Clean-Room Status:** 100% architectural metadata only (zero proprietary JS/CSS copied, zero PII, zero tokens).  
> **Machine-Readable Companion:** [`docs/ghl-live-architecture-xray.json`](../ghl-live-architecture-xray.json)  
> **Completes All 10 Clean-Room Research Dossiers:** Odoo 19/20 Community & Enterprise (`01`–`04`) + GoHighLevel Complete API/UI/Backend (`05`–`08`, `10`) + Open Banking, Open Security & Stark Varg UX (`09`).

---

## 1. Live GoHighLevel Frontend & Internal Backend X-Ray (Observed Live in Authenticated Session)

Walking 19 live screens populated with synthetic hospitality data revealed GoHighLevel's true production topology — exposing **far more than the public REST API documents**:

### 1.1 Shell & Real-Time Architecture
- **Frontend Runtime:** **Vue `3.5.42`** SPA shell (`mainAppVersion: 2340`, `manifestVersion: 2340.8509`) orchestrating **`141` Module-Federation micro-frontends** from `appcdn.leadconnectorhq.com` and `static.leadconnectorhq.com`.
- **Client State Complexity:** **`88` Vuex store modules** + **`18` Pinia stores** (for the new `Ask AI` / `Vibe` copilot layer) + **`1,063` live Vue Router routes** (`888` sub-account routes + `175` agency/root routes).
- **Split-Brain Backend Gateways:**
  1. **`backend.leadconnectorhq.com`** — internal BFF microservices gateway (**`145` unique live endpoints across `44` microservices** captured just across 19 screens!). Powers Reporting, Reputation, Integrations, CDP Attribution (`cdp/reports`), RBAC permissions, Dynamic Smart Lists (`lists/dynamic`), Scoring, Email Health, Phone/KYC/A2P, Yext, and Reselling.
  2. **`services.leadconnectorhq.com`** — public/modern API gateway (`667` official ops + live internal endpoints like `POST /contacts/search/opensearch`, `GET /contacts/smartlist/search`, `GET /conversations/sla-settings`, `GET/POST /custom-fields/conditional-fields`, `GET /labs/features/location`, `GET /copilot/ask-ai/computer-session/activity`).
  3. **`client-app-automation-workflows.leadconnectorhq.com`** — isolated Workflow Builder iframe domain.
  4. **Google Cloud Firestore (`Listen/channel`) + Firebase Identity Toolkit (`signInWithCustomToken`)** — real-time inbox/presence/notification streaming & auth session minting.

### 1.2 All `141` Federated Micro-Frontends (Grouped by Business Capability)
- **CRM, Inbox & Telephony (17):** `contactsApp`, `contactsHighriseApp`, `ghlContactRestoreApp`, `bulkActionsApp`, `conversationsApp`, `conversationsV2App`, `conversationsUtilitiesApp`, `powerDialerApp`, `phoneIntegrationApp`, `opportunitiesApp`, `tasksApp`, `scoringApp`, `snippetsApp`, `preferenceManagementApp`, `customObjectsApp`, `customFieldsApp`, `customValuesApp`
- **Calendars, Hospitality & Field Verticals (12):** `calendarComponentsApp`, `calendarMeetingsApp`, `calendarRentalsApp`, `calendarServicesApp`, `calendarSettingsApp`, `appointmentModalApp`, `meetingsApp`, **`restaurantsApp`** (floor, menu, reservations, online ordering, pickup/delivery!), **`fieldServicesApp`** (jobs, visits, estimates, timesheets!), **`eventsManagementApp`**, **`ticketingApp`**, `crmObjectsSettingsApp`
- **Payments, Loyalty, Wallet & Docs (17):** `paymentsApp`, `leadgenPaymentsApp`, `leadgenPaymentLinksApp`, `invoicesApp`, `invoicesIntegrationsApp`, `estimatesApp`, `documentsApp`, `proposalsEstimatesApp`, `proposalsEstimateTemplateApp`, `productsApp`, `storeCatalogApp`, `storeWidgetApp`, `ecommerceApp`, **`giftCardsApp`**, **`loyaltyApp`**, **`walletKitApp`** (Apple/Google Wallet passes + QR register scanner!), `qrCodeBuilderApp`, `qrCodeListApp`
- **Tracking, Marketing, Social, Ads & Reputation (19):** **`externalTrackingApp`**, `adPublishingApp`, `socialPlannerApp`, `emailMarketingApp`, `emailBuilderMfApp`, `emailBuilderMfaApp`, `emailSequenceApp`, `emailInfraRemoteApp`, `lcEmailApp`, `defaultEmailTemplatesApp`, `emailHomeV2App`, `emailPreviewApp`, `reputationApp`, `reputationBuilderApp`, `reputationWidgetsApp`, `yextApp`, `seoApp`, `schemaMarkupApp`, `reportingApp`
- **Sites, Funnels & Communities (19):** `funnelWebsiteApp`, `funnelWebsiteAnalytics`, `funnelWebsiteDomainApp`, `funnelAiPreviewApp`, `formSurveyApp`, `quizResultBuilderApp`, `chatWidgetApp`, `blogsApp`, `clientPortalBuilder`, `communitiesApp`, `goKollabApp`, `membershipApp`, `membershipAnalyticsApp`, `membershipSettingsApp`, `certificatesApp`, `wordpressApp`, `domainConnectApp`, `domainResellingApp`, `mediaCenterApp`, `mediaEditorApp`, `countdownTimerApp`, `brandBoardsApp`, `redirectApp`
- **2026 AI & Vibe Suite (17):** `copilotApp` (Ask AI), `aiGrowthApp`, `aiEmployeesApp`, `agentStudioApp`, `agentBuilderApp`, `agentHealthApp`, `agentLogsApp`, `superagentsApp`, `industryAgentsApp`, `voiceAiApp`, `knowledgeBaseApp`, `contentAIApp`, `notesAiApp`, `performanceAiApp`, `visibilityAiApp`, `vibeStudioApp`, `vibeEditorApp`
- **Platform, Integrations & Agency SaaS (20):** `integrationsApp`, `leadconnectorIntegrationsApp`, `marketplaceApp`, `actionsPlatformApp`, `bladePlatformApp`, `switchyardApp`, `snapshotsApp`, `templateLibraryApp`, `featurePermissionsApp`, `featureDiscoveryApp`, `labsApp`, `saasApp`, `resellingApp`, `agencyDashboardApp`, `platformBillingApp`, `locationBillingApp`, `affiliateDashboardApp`, `onboardingApp`, `launchpadApp`, `desktopCustomizerApp`

### 1.3 Live `Settings → Integrations` Catalog (`58` Observed Items)
- **Ads & Lead Gen:** `Facebook`, `Instagram`, `Google`, `Google Lead Ads`, **`OpenAI Ads`** (*ChatGPT ads — `GET /ad-publishing/openai/marketplace-connection`!*), `LinkedIn`, `TikTok Lead Ads`, `TikTok Messaging`, `Google Merchant Center`
- **Messaging & Calendar:** `Google Calendar`, `WhatsApp`, `Slack`
- **Accounting (GHL's Missing Core!):** `Payments and Checkout`, `Xero`, `QuickBooks`, `Wave`
- **Commerce & Ops:** `Shopify`, `WooCommerce`, `Printful`, `Printify`, `Shippo`, `Shipstation`, `Clio`, `Canva`, `Notion`, `ClickUp`, `Airtable`

### 1.4 Internal Backend Microservices Observed Live (`backend.leadconnectorhq.com`, `44` Services)
| Service Prefix | Live Calls Captured | Key Hidden Backend Routes Revealed |
|---|---:|---|
| `/reporting` | 16 | `GET /reporting/ads-manager/facebook-ads`, `GET /reporting/ads-manager/google-ads`, `GET /reporting/dashboards` *(+13 more in JSON)* |
| `/integrations` | 13 | `GET /integrations/clio/connectionStatus`, `GET /integrations/facebook/{LOCATION_ID}/connection`, `GET /integrations/facebook/{LOCATION_ID}/marketplace-connection` *(+10 more in JSON)* |
| `/localization` | 13 | `GET /localization/da/`, `GET /localization/de/`, `GET /localization/en-US/` *(+10 more in JSON)* |
| `/reputation` | 10 | `GET /reputation/aggregations/total`, `GET /reputation/aggregations/trend`, `GET /reputation/configs` *(+7 more in JSON)* |
| `/calendars` | 7 | `GET /calendars/groups-category/rental`, `GET /calendars/groups-category/service`, `GET /calendars/location-records/{LOCATION_ID}` *(+4 more in JSON)* |
| `/phone-system` | 7 | `GET /phone-system/kyc-verification/status`, `GET /phone-system/numbers/location/{LOCATION_ID}/dialer`, `GET /phone-system/sub-account/is-a2p-registration-restricted/{LOCATION_ID}` *(+4 more in JSON)* |
| `/locations` | 6 | `GET /locations/{LOCATION_ID}`, `GET /locations/{LOCATION_ID}/conversationChannels/SMS`, `GET /locations/{LOCATION_ID}/customFields/search` *(+3 more in JSON)* |
| `/onboarding` | 4 | `GET /onboarding/info/widget-info`, `GET /onboarding/kickoff-scheduling/status`, `GET /onboarding/version/{COMPANY_ID}` *(+1 more in JSON)* |
| `/opportunities` | 4 | `GET /opportunities/attribution/revenueOpp`, `GET /opportunities/pipelines`, `GET /opportunities/pipelines/` *(+1 more in JSON)* |
| `/reselling` | 4 | `GET /reselling/configuration/location/{LOCATION_ID}/Prospecting`, `GET /reselling/configuration/location/{LOCATION_ID}/WORDPRESS_V1`, `GET /reselling/configuration/location/{LOCATION_ID}/seo_search_atlas` *(+1 more in JSON)* |
| `/contacts` | 3 | `GET /contacts/`, `GET /contacts/attribution/aggregate`, `GET /contacts/views/current` |
| `/conversations` | 3 | `GET /conversations/providers/twilio/fetch`, `POST /conversations/inbox-bootstrap`, `POST /conversations/manual-actions` |
| `/funnels` | 3 | `GET /funnels/funnel/folder/entities`, `GET /funnels/funnel/folder/list`, `GET /funnels/funnel/list` |
| `/isv_service` | 3 | `GET /isv_service/compliance/{COMPANY_ID}/standard-registration/{LOCATION_ID}/campaign`, `GET /isv_service/compliance/{COMPANY_ID}/standard-registration/{LOCATION_ID}/secondary-customer-profile`, `GET /isv_service/tollFree/{COMPANY_ID}/list/{LOCATION_ID}` |
| `/social-media-posting` | 3 | `GET /social-media-posting/global-settings`, `GET /social-media-posting/{LOCATION_ID}/accounts`, `POST /social-media-posting/statsig-events/onboarding` |
| `/store` | 3 | `GET /store/meta-marketplace`, `GET /store/shopify/{LOCATION_ID}`, `GET /store/woocommerce/{LOCATION_ID}` |
| `/workflows-marketplace` | 3 | `GET /workflows-marketplace/integration-apps`, `GET /workflows-marketplace/integration/slack/integrations`, `GET /workflows-marketplace/integration/slack/marketplace-connection` |
| `/yext` | 3 | `GET /yext/available/{LOCATION_ID}`, `GET /yext/lc-listings/{LOCATION_ID}/entities`, `GET /yext/reselling/location/{LOCATION_ID}` |
| `/ad-publishing` | 2 | `GET /ad-publishing/openai/marketplace-connection`, `GET /ad-publishing/reselling/configuration/location/{LOCATION_ID}` |
| `/appengine` | 2 | `GET /appengine/google/get_views`, `GET /appengine/twilio/subaccount/{LOCATION_ID}` |
| `/cdp` | 2 | `GET /cdp/reports/{LOCATION_ID}/events`, `GET /cdp/reports/{LOCATION_ID}/total-events` |
| `/cpaas` | 2 | `GET /cpaas/voice/call-list/gate`, `POST /cpaas/numbers/selection/voice` |
| `/feature-permissions` | 2 | `GET /feature-permissions/agencies/{COMPANY_ID}/plan-overrides`, `GET /feature-permissions/rbac/locations/{LOCATION_ID}/permissions` |
| `/invoices` | 2 | `GET /invoices/`, `GET /invoices/dashboard` |
| `/membership` | 2 | `GET /membership/locations/{LOCATION_ID}/settings/builder-settings`, `GET /membership/locations/{LOCATION_ID}/settings/site-info/` |
| `/oauth` | 2 | `GET /oauth/integration`, `GET /oauth/public/integration` |
| `/payments` | 2 | `GET /payments/currency`, `GET /payments/integrations/provider/connected` |
| `/saas-api` | 2 | `GET /saas-api/location-metadata/{LOCATION_ID}`, `GET /saas-api/location-metadata/{LOCATION_ID}/usageLimit` |
| `/workflow` | 2 | `GET /workflow/{LOCATION_ID}/`, `GET /workflow/{LOCATION_ID}/list` |
| `/affiliate-manager` | 1 | `GET /affiliate-manager/{LOCATION_ID}/location-customization` |
| `/communities` | 1 | `GET /communities/{LOCATION_ID}/groups` |
| `/companies` | 1 | `GET /companies/{COMPANY_ID}` |
| `/custom-data` | 1 | `GET /custom-data/social-media` |
| `/email-isv` | 1 | `GET /email-isv/analytics/email/health-report-data` |
| `/internal-tools` | 1 | `GET /internal-tools/billing/company/{COMPANY_ID}/plan` |
| `/lists` | 1 | `GET /lists/dynamic/{LOCATION_ID}/` |
| `/objects` | 1 | `GET /objects/` |
| `/saas-billing-v2` | 1 | `GET /saas-billing-v2/billing-config/LOCATION/{LOCATION_ID}/contentAI` |
| `/saas_service` | 1 | `GET /saas_service/subscription-plans/{COMPANY_ID}` |
| `/scoring` | 1 | `GET /scoring/profile` |
| `/user-preferences` | 1 | `GET /user-preferences/{USER_ID}` |
| `/vibe-ai` | 1 | `GET /vibe-ai/projects` |
| `/logs` | 1 | `POST /logs/metric` |
| `/marketplace` | 1 | `POST /marketplace/core/apps/connection-status/bulk` |

---

## 2. The Core Architectural Revelation: Why Both Odoo AND GoHighLevel Break Down — And How Statera Unifies Them

| Failure in Legacy Platforms | Odoo 19/20 | GoHighLevel | **Statera (DHH + Omarchy + Stark Varg)** |
|---|---|---|---|
| **Runtime Complexity** | 52,244 files, 671 Python/XML addons, Postgres, Enterprise paywall | 141 micro-frontends, 88 Vuex + 18 Pinia stores, 1,063 routes, 43+ microservices, OpenSearch + Firestore | **1 static Rust binary (~12 MB) + 1 SQLite WAL file** ("one file = your whole company") |
| **Financial Truth** | Strong GL/FIFO/POS, weak CRM/attribution/marketing | **Zero accounting** (begs for QuickBooks/Xero/Wave), fake pipeline ROAS, carrier rebilling tax | **Unified GL + FIFO + XRechnung + German BSI TSE POS + CRM + Attribution in one atomic transaction** |
| **Safety & Compliance** | Dynamic Python, advisory-only AI readonly flags | Bolted-on `flowguard` after infinite-loop/opt-out incidents; US-hosted cloud | **114+ Lean 4 theorems (`0 sorryAx`) + `cedar-policy` (Rust+Lean RBAC) + IWinter PQC (`ML-DSA-65`, `X25519MLKEM768`, `age1pq1`)** |
| **Ease of Use for Older Business Owners** | Overwhelming 305-toggle ERP menus | 18 sidebar pillars + 22 settings tabs + 95 sub-routes | **Stark Varg Dual-Mode UX:** 5 plain-language daily actions in sunlit **Stark Chalk** or matte **Stark Obsidian** (`Simple Mode` default, `Ctrl+K` → `Pro/Engineer Mode`), Passkey Face ID/Touch ID login |

---

## 3. Master Build Roadmap — Combining All 10 Dossiers into Statera

All reverse engineering is now **100% complete**. Every new capability below builds directly onto our already-verified foundation (`Slices S1–S6.1`: `114` Lean 4 theorems, `25/25` tests, `0` clippy warnings, `0` Trivy CVEs):

### Slice S7 — Stark Varg Dual-Mode UI + Attribution Vault + DSGVO-Proved CAPI + 6-Channel Inbox
1. **Stark Varg Industrial-Simple UI (`web.rs` + `ui/rune/`):**
   - `STARK OBSIDIAN` (`#09090B` / `#F4F4F5` / `#E11D48`) + `STARK CHALK` (`#F7F7F5` / `#0A0A0C` / `#D90429`, `>16:1` AAA contrast) with 1-click toggle.
   - **Simple Mode (Default for Older Business Owners):** 5 huge plain-language daily stations (*1. Inbox · 2. Bookings · 3. Deals · 4. Money & POS · 5. Verify & Backup*) with big tabular-numeral KPIs (*Today's Cash · Open Bookings · Unread Messages · Unpaid Invoices*).
   - **Pro / Engineer Mode toggle (`?mode=pro` / `Ctrl+K`):** reveals full SKR03/04 Trial Balance, FIFO layers, Workflow DAGs, Pons Inspector, Odoo `/json/2/`, MCP, and Lean 4 Proofs.
2. **New Lean 4 Proof Module `proof/AttributionAndCapi.lean` (+12 theorems → `126` total):**
   - Formal proofs for write-once `first_touch` immutability, explicit DSGVO `ConsentBasis::Consent` gate before any Meta CAPI / Google Offline / Custom Audience dispatch, deterministic `event_id` deduplication, SHA-256 PII hashing before ad export, and exact posted Invoice/POS net-revenue binding (**True Cash ROAS**).
3. **First-Party Tracking & Conversions Core:**
   - `<4 KB` `/t.js` external tracking snippet + `POST /t/collect` storing exact 18-field first/last-touch (`utm_*`, `gclid`, `wbraid`, `gbraid`, `fbclid`, `msclikid`, `dclid`, `fbc`, `fbp`, `fb_event_id`) + **Trigger Links (`/r/:slug`)** + **Call/DNI Attribution Log**.
   - **DSGVO-Gated Server-Side Conversions Outbox** (Meta CAPI + Google Offline Conversions + GA4 Measurement Protocol) fired from real Invoice/POS/Booking events.
   - **Unified 6-Channel Omnichannel Inbox** (`Email`, `SMS`, `Call`, `WhatsApp`, `FB`, `GMB`) + **Meta Lead Ads Instant Form webhook receiver** + **Google Business Profile review ingest & reply queue**.

### Slice S8 — Open Banking, German Fiscal Export, Hospitality & Loyalty Wallet, Open Security
1. **Open Banking & Instant €0-Fee Payments (`proof/BankingAndSecurity.lean`, +10 theorems → `136` total):**
   - Pure-Rust **SEPA GiroCode (EPC QR SVG)** embedded automatically on every Statera invoice.
   - Native **ISO 20022 `camt.053` bank statement parser** + **`pain.001` SEPA Credit Transfer generator** with Passkey dual-control approval + idempotent transaction deduplication (`(bank_account_id, tx_hash)`).
   - Pluggable `BankFeedAdapter` supporting **FinTS 3.0 / HBCI** (direct German Sparkassen/Volksbanken) and **PSD2 / Enable Banking / GoCardless**.
   - **DATEV EXTF Buchungsstapel CSV** + **ZUGFeRD 2.3 PDF/A-3** + **DSFinV-K 3.0 readiness** + Hardware USB TSE / Fiskaly adapter.
2. **Open Security Core:**
   - **`cedar-policy` (Rust + Lean 4 verified)** declarative authorization policies (e.g., *Server/Waiter*, *Manager*, *Steuerberater Read-Only*, *Owner*, *Bounded AI Agent*).
   - **`webauthn-rs` Passkeys** (Face ID / Touch ID / YubiKey — zero passwords to forget!) + optional **SQLCipher** encryption at rest + **Cosign** signed container releases & CycloneDX SBOM.
3. **High-ROI Local-Business Vertical Gems (Discovered in Live GHL X-Ray!):**
   - **Hospitality Mode (`restaurants`):** Floor/table map + menu catalog + zero-overlap table/banquet reservations + pickup/event orders tied directly into POS/TSE & GL.
   - **Digital Loyalty & Gift Cards (`loyalty` + `walletKit`):** QR stamp/points cards & gift vouchers with double-entry deferred-liability accounting (zero SaaS fee!).
   - **Smart Lists, Custom Objects & Local SQLite FTS5 Knowledge Base** exposed over MCP.

### Slice S9 — Omarchy Server / My Own Data Center Public Launch (`Modc-app-store`)
- Rootless Podman container verification (`Dockerfile`, `/up`, persistence under `${APP_DATA_DIR}`, Stark Varg UI smoke test).
- Sibling app & official MCP federation guides (`Umami`, `Postiz`/`Cogsend`, `Listmonk`, `DocuSeal`, `Writebook`, `google-ads-mcp`, `google-analytics-mcp`, `meta-ads-mcp`, `instagram-mcp`).
- Public release (`HemangKumawat/statera` `v0.1.0`, Cosign-signed `ghcr.io/hemangkumawat/statera:0.1.0`, PR to `MyOwnDataCenter/Modc-app-store` on verified-free port `8432`).
