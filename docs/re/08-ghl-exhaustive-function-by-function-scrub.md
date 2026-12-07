# Reverse-Engineering Dossier 08 — Exhaustive Function-by-Function GoHighLevel Scrub (Zero Omissions)

> **Generated:** 2026-12-07 · **Official Specs Commit:** `0af86a4` (`GoHighLevel/highlevel-api-docs`, `CC0-1.0`)
> **Coverage:** **667 unique official REST API operations** (`627` v3 + `40` v2-only) across **44 modules** · **59 webhooks** · **16 UI sidebar/settings/agency areas** · **68 workflow triggers** · **87 workflow actions** · **40 live feature flags** · **36 live MCP tools**.
> **Machine-readable twin:** `docs/ghl-complete-function-catalog.json`

## 1. Live Production Verification Ledger (Agency PIT + Location PIT + Live MCP)

| Probe Group | Live HTTP Result | Verified Routes / Findings |
|---|---|---|
| REST v2 Sub-Account Core (30 endpoints) | `200 / 201 OK (30/30)` | locations, customFields, customValues, tags, templates, users, pipelines, opportunities, contacts, calendars, calendarGroups, workflows, forms, surveys, conversations, products, invoices, invoiceSchedules, objects, campaigns, links, funnels, blogs, medias, emailBuilder, payments/*, socialAccounts, businesses |
| REST v2 Extra Official Routes (7 endpoints) | `200 OK (7/7)` | proposals/document, proposals/templates, store/shipping-zone, associations, locations/timezones, opportunities/lost-reason, voice-ai/agents + knowledge-bases + brand-boards + phone-system/number-pools + agent-studio/public-api/agents |
| REST v2 Agency-Scoped (Agency PIT) | `200 OK (6/6)` | locations/search, companies/{id}, snapshots, users/search?companyId, locations/{id}, saas-api |
| Live HighLevel MCP Server (ghl-mcp v1.0.0) | `200 OK (36 tools listed; 5/5 executed)` | opportunities_get-pipelines, locations_get-custom-fields, contacts_get-contacts, conversations_search-conversation, payments_list-transactions |
| Live Gateway Present — Needs OAuth / Scope / Params | `400 / 401 / 422` | ad-publishing/{facebook,google,linkedin}/integration (pricingModel: connect_your_bm), contacts/smart-lists (400), reputation/reviews (401), conversations/preferences/custom-subtypes (401), custom-menus (401), locations/permissions (401), chat-widget/list (422) |
| Confirmed Non-Existent on Live Gateway (Disproved Community MCP Guesses) | `404 Not Found` | phone-system/recordings, phone-system/byoc/trunks, phone-system/voicemail, email-isv/domains, email-isv/providers, courses/products, affiliate-manager/affiliates |

## 2. Complete UI Surface Scrub (Every Sub-Account Sidebar Section, 22 Settings Tabs & 8 Agency Screens)

| UI Area | Public API Status | Every Key Function & Sub-Tab | Statera Disposition |
|---|---|---|---|
| **Launchpad** | UI-ONLY (No REST) | Connect Google/FB, Connect Domain, Mobile App Link, Stripe Connect, Import Contacts, Add Team | BUILT+S7 (Single-page Omarchy onboarding checklist) |
| **Dashboard** | UI-ONLY (Aggregates REST) | Opportunity Status/Value/Conversion widgets, Funnel/Stage Distribution, Tasks, Manual Actions, Lead Source Report, Google/FB Ads summary widgets, Custom Dashboard Builder | BUILT (S6 Cockpit + S7 Cash-ROAS widgets) |
| **Conversations** | REST (25) + UI | Unified Inbox (SMS/Email/WhatsApp/FB/IG/GBP/TikTok/LiveChat/Calls/Reviews), Manual Actions Queue, Templates/Snippets, Trigger Links picker, Internal Comments (@mentions), Call Recording Player, Unread/Recents/Starred Filters | SLICE S7 (Unified 6-ch Inbox + review-reply) |
| **Calendars** | REST (59) + UI | Personal Booking, Round Robin (equal/priority), Collective (multi-host), Class Booking (group seats), Service Menu + Rooms/Equipment, 2-Way Google/Outlook/iCloud Sync, Google Meet/Zoom auto-links, Payment-at-booking, Pixel ID | BUILT (S5 half-open reservations) + S8 (availability + 2-way ICS/Google sync) |
| **Contacts** | REST (31) + UI | Master CRM table, Smart Lists (saved dynamic filters), Bulk Actions (SMS/Email/Tag/Workflow/Merge/Export/Delete), Manage Lead Scoring Rules, Restore Deleted Contacts, Tasks & Notes, Companies/Businesses tab, 18-field First/Last Attribution card | BUILT (S6) + S7 (Attribution) + S8 (Smart Lists/Scoring) |
| **Opportunities** | REST (12) + UI | Visual Kanban Pipelines, Stage win-probability, Bulk move/export, Lost reasons, Tags/Followers, 1-click Deal -> Quote/Order (Statera upgrade!) | BUILT (S6) |
| **Payments** | REST (83) + UI | Invoices (one-time/recurring), Estimates/Quotes, Documents & Contracts (e-sign), Orders & Transactions, Subscriptions, Payment Links, Text2Pay, Products & Prices, Coupons, Tax Rates, Stripe/Square/PayPal/NMI/Authorize.net/Razorpay | BUILT (S1-S5 ERP/XRechnung/POS/TSE/Subs) + S8 (Stripe/SEPA payment links) |
| **Marketing** | REST (160+) + UI | Social Planner (10 platforms + CSV + category queues + analytics), Email Marketing (Campaigns, Drag-Drop Builder, Templates, A/B stats), Trigger Links, Affiliate Manager (campaigns, affiliates, payouts), Ad Manager (Meta/Google/LinkedIn), Brand Boards & Voices, Snippets, Countdown Timers | S7 (Trigger Links, CAPI, Lead Forms) + DELEGATE (Postiz, Listmonk, official Ads MCPs) |
| **Automation** | REST (1) + UI-ONLY Builder | Visual Workflow DAG Builder, 75+ Triggers / 115+ Actions, Workflow Recipes/Templates, Execution History & Enrollment Logs, Visual Stats View, Global Workflow Settings (re-entry, timezone, stop-on-response), Content/Workflow AI | BUILT (S6 Lean-proved DAG) + S7 (CAPI/Google/Webhook/Wait/Split actions) |
| **Sites** | REST (35) + UI-ONLY Builders | Funnels (multi-step + A/B + order bumps), Websites (drag-drop), E-Commerce Stores, Blogs, WordPress Managed Hosting, Client Portal (white-label), Forms Builder, Surveys Builder, Quizzes, Chat Widget, QR Code Generator, URL Redirects, Media Storage, External Tracking Script | S7 (/t.js tracking, Chat Widget, Forms, Redirects) + DELEGATE (Astro/Hugo/Ghost/Umami) |
| **Memberships** | REST (1) + UI-ONLY | Courses (Products/Categories/Lessons/Video hosting/Drip), Offers & Checkout, Certificates & Credentials, Communities (GoKollab groups, gamification, leaderboards, community affiliates), Student Analytics | DELEGATE (Writebook / dedicated LMS) |
| **Reputation** | REST (1 reply) + UI-ONLY | Overview & Sentiment Trends, Automated Review Requests (SMS/Email/WhatsApp), Google & Facebook Reviews Feed + Live Reply, Dispute/Flagging, Embeddable Review Widgets, Listings Management (Yext paid add-on) | BUILT (S6 anti-storm review requests) + S7 (GBP review sync & reply) |
| **Reporting** | UI-ONLY (No REST) | Google Ads Report, Facebook Ads Report, Multi-Touch Attribution Report (First/Last Touch Revenue), Call Reporting (volume, duration, recordings, DNI pools), Agent/Staff Leaderboard, Appointment Report, Custom Report Builder (scheduled PDFs) | S7 (Real-Cash ROAS Attribution Report tied to GL/Invoices/POS!) + Umami + official Ads MCPs |
| **AI Employee** | REST (48) + UI | Voice AI Agents (inbound/outbound + call logs + actions), Conversation AI Bots (multi-channel + booking), Reviews AI (auto-reply), Funnel/Website AI, Content AI, Workflow AI, Agent Studio, Knowledge Bases + Web Crawler | BUILT (MCP + AgentGate.lean) + S8 (SQLite FTS5 KB) + BRIDGE (Voice AI) |
| **Sub-Account Settings (22 Tabs)** | MIXED | Business Profile, My Profile, Billing & Wallet, My Staff & Permissions, Opportunities & Pipelines, Automation, Calendars & 2-Way Sync, Conversation AI / Voice AI, Email Services (LC Email / SMTP / Dedicated Domain DNS), Phone Numbers (LC Phone / Twilio / Number Pools / A2P 10DLC / SHAKEN-STIR / IVR / Missed-Call Text-Back), WhatsApp, Custom Fields, Custom Values, Manage Scoring, Domains, Media Storage, URL Redirects, Integrations (Google/GBP/GA4/FB/IG/TikTok/LinkedIn/Stripe/QuickBooks/Xero/Shopify/Woo/Slack/Clio), Private Integrations (PIT), Tags, Audit Logs, Labs (Beta Toggles) | NATIVE (Statera settings + encrypted vault + OAuth 2.1 + Audit Chain) |
| **Agency Level (8 Tabs)** | REST (30) + UI | Sub-Accounts Provisioning, Account Snapshots (Build/Push/Share), SaaS Configurator ($497 plans + auto-provision), Rebilling Markup (SMS/Email/Calls/AI/WhatsApp), White-Label Desktop/Mobile/API Domain, Agency Staff & Permissions, Reselling / Marketplace, Agency Billing & Audit Logs | BUILT (Multi-Company + ML-DSA-65 Snapshots); OMIT (SaaS rebilling/markup) |

## 3. Complete Workflow Automation Engine Scrub (68 Triggers · 87 Actions)

### 3.1 Workflow Triggers (All Categories)
- **1. Contact (10):** Contact Created · Contact Changed (any standard/custom field) · Contact Tag Added / Removed · Contact DND Status Updated · Birthday Reminder · Custom Date Reminder · Note Added / Changed · Task Added / Completed / Reminder · Contact Engagement Score Changed · Customer Source Changed
- **2. Conversations, Calls & Social (12):** Customer Replied (SMS/Email/WhatsApp/FB/IG/GBP/LiveChat) · Email Event (Delivered/Opened/Clicked/Bounced/Unsubscribed/Complained) · Call Status (Completed/Busy/No-Answer/Voicemail/Missed-Call) · IVR Keypad Digit Pressed · Facebook Lead Form Submitted · Instagram Lead Form Submitted · TikTok Lead Form Submitted · LinkedIn Lead Form Submitted · Facebook Comment on Post · Instagram Comment on Post · GBP Message Received · Chat Widget Submitted
- **3. Forms, Surveys, Quizzes & Tracking (6):** Form Submitted · Survey Submitted · Quiz Submitted · Trigger Link Clicked · Video Tracking (% watched) · Number Validation Result
- **4. Appointments & Calendars (4):** Appointment Status Changed (New/Confirmed/Cancelled/No-Show/Showed/Invalid) · Customer Booked Appointment · Service Booking Created/Updated · Appointment Reminder Offset
- **5. Opportunities & Pipelines (5):** Opportunity Created · Opportunity Changed · Opportunity Status Changed (Open/Won/Lost/Abandoned) · Pipeline Stage Changed · Stale Opportunity (no update in N days)
- **6. Payments, Invoices, Documents & E-Commerce (12):** Invoice Created / Sent / Viewed / Paid / Partially Paid / Voided / Overdue · Estimate Accepted / Declined · Document / Contract Sent / Signed / Completed · Order Form Submitted · Order Placed / Fulfilled · Payment Received / Failed / Refunded · Subscription Created / Renewed / Cancelled / Payment Failed · Shopify Order Placed / Abandoned Checkout / Fulfilled · WooCommerce Order / Cart Event · Coupon Redeemed · Text2Pay Paid · Stripe Charge Event
- **7. Reputation (2):** New Review Received (Google / Facebook) · Review Rating Threshold Matched
- **8. Courses, Memberships & Communities (9):** New Signup / Offer Access Granted / Revoked · Membership Login · Category/Lesson Started or Completed · Product Completed · Quiz/Assessment Passed or Failed · Certificate Issued · Community Group Member Joined / Left · Community Post Created · Community Comment Added
- **9. Affiliates & Custom Objects (5):** Affiliate Enrolled · New Affiliate Lead · New Affiliate Sale · Custom Object Record Created / Updated / Deleted · Association Created / Deleted
- **10. Developer & External (3):** Inbound Webhook (catch arbitrary JSON) · External Scheduler / Cron Trigger · Marketplace App Custom Trigger

### 3.2 Workflow Actions (All Categories)
- **1. Messaging & Comms (13):** Send Email · Send SMS · Send WhatsApp (Template or Session) · Send Internal Notification (Email/SMS/App) · Send Review Request · Outbound Call / Connect Call (Whisper + Bridge) · Voicemail Drop (Ringless) · Send Facebook Messenger · Send Instagram DM · Send GBP Message · Send Live Chat / Webchat · Reply to FB/IG Comment · Manual Action Queue (Manual SMS / Manual Call)
- **2. CRM, Contacts & Custom Objects (16):** Create / Update Contact · Find Contact · Delete Contact · Add / Remove Contact Tag · Add / Remove Contact Followers · Assign to User (Single or Round Robin) · Remove Assigned User · Add Note · Add Task · Set Contact DND (Global or Per-Channel) · Modify Lead Engagement Score · Copy Contact to Another Sub-Account · Create / Update / Clear Custom Object Record · Create / Remove Association · Add to / Remove from Company (Business) · Update Custom Value
- **3. Pipelines & Opportunities (4):** Create / Update Opportunity · Remove Opportunity · Move Pipeline Stage · Update Opportunity Status / Value / Lost Reason
- **4. Appointments & Calendars (4):** Update Appointment Status · Book Appointment · Reschedule / Cancel Appointment · Send Appointment Reminder
- **5. Flow Control, Pacing & Data Transforms (14):** Wait (Time Delay / Wait for Event / Wait for Condition / Resume on Business Hours) · If / Else Conditional Branching · Split (A/B Percentage Test) · Drip Mode (Batch Pacing) · Go To (Jump to Node — source of infinite-loop bugs GHL had, proved bounded in Statera!) · Goal Event (Pull forward on milestone) · Add to Workflow / Remove from Workflow · Math Operation · Date / Time Formatter · Text Formatter · Number Formatter · Array Functions (Filter/Find/Join/Line-Items) · Custom Code (JavaScript / Python) · Event Start Date Set
- **6. IVR & Telephony (6):** IVR Gather Input on Call (Keypad Menu) · IVR Say / Play Message · IVR Connect Call (Ring Group / User) · IVR Record Voicemail · IVR End Call · Lookup / Validate Phone Number
- **7. Ad Platform Conversions & Audiences (5):** Facebook Conversions API (CAPI) — Server-Side Event (with fbEventId dedup) · Add to / Remove from Facebook Custom Audience · Add to Google Ads (Offline Conversion via gclid/wbraid/gbraid) · Add to / Remove from Google Customer Match Segment · TikTok Events API / Conversions Push
- **8. Payments, Invoices & Documents (8):** Send Invoice · Create / Send Estimate · Send Document / Contract Template · Stripe One-Time Charge · Send Payment Link / Text2Pay · Record Manual Payment · Apply Coupon · Create Subscription
- **9. Courses, Communities & Affiliates (7):** Grant / Revoke Course Offer Access · Issue Certificate · Grant / Revoke Community Group Access · Add to Affiliate Campaign · Update Affiliate Commission · Grant Client Portal Access · Send Portal Magic Link
- **10. AI & External Integrations (10):** GPT / Workflow AI Prompt (Summarize, Classify, Draft, Translate, Sentiment) · Conversation AI Bot Reply / Sleep / Wake · Voice AI Trigger / Call End Handler · Reviews AI Draft/Reply · Outbound Custom Webhook (GET/POST/PUT/DELETE) · Slack Send Message · Google Sheets Lookup / Create / Update Row · Airtable / Notion / QuickBooks Sync · Marketplace App Custom Action · Eliza Agent Platform Action

## 4. All 59 Official Webhook Event Types

`oauth/WebhookAuthentication` · `AppInstall` · `AppUninstall` · `AppointmentCreate` · `AppointmentDelete` · `AppointmentUpdate` · `AssociationCreate` · `AssociationDelete` · `AssociationUpdate` · `CampaignStatusUpdate` · `ContactCreate` · `ContactDelete` · `ContactDndUpdate` · `ContactTagUpdate` · `ContactUpdate` · `ConversationUnreadWebhook` · `InboundMessage` · `InvoiceCreate` · `InvoiceDelete` · `InvoicePaid` · `InvoicePartiallyPaid` · `InvoiceSent` · `InvoiceUpdate` · `InvoiceVoid` · `LCEmailStats` · `LocationCreate` · `LocationUpdate` · `NoteCreate` · `NoteDelete` · `NoteUpdate` · `ObjectSchemaCreate` · `ObjectSchemaUpdate` · `OpportunityAssignedToUpdate` · `OpportunityCreate` · `OpportunityDelete` · `OpportunityMonetaryValueUpdate` · `OpportunityStageUpdate` · `OpportunityStatusUpdate` · `OpportunityUpdate` · `OrderCreate` · `OrderStatusUpdate` · `OutboundMessage` · `PlanChange` · `PriceCreate` · `PriceDelete` · `PriceUpdate` · `ProductCreate` · `ProductDelete` · `ProductUpdate` · `ProviderOutboundMessage` · `RecordCreate` · `RecordDelete` · `RecordUpdate` · `RelationCreate` · `RelationDelete` · `TaskComplete` · `TaskCreate` · `TaskDelete` · `UserCreate`

## 5. Complete Module-by-Module Function Ledger — ALL 667 Unique Official API Operations

Every single `(METHOD, path)` across GoHighLevel's entire `v3` + `v2` OpenAPI specification tree (zero sampling, zero omissions):

### `ad-manager` — 5 operations · Statera: **BRIDGE / S7+MCP**
*Legacy v2 alias of ad-publishing*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v2-only` | `DELETE` | `/ad-publishing/facebook/adsets/{adsetId}` | Delete ad set |
| `v2-only` | `POST` | `/ad-publishing/facebook/adsets/{adsetId}/duplicate` | Duplicate ad set |
| `v2-only` | `POST` | `/ad-publishing/facebook/adsets/{adsetId}/pause` | Pause ad set |
| `v2-only` | `POST` | `/ad-publishing/facebook/adsets/{adsetId}/resume` | Resume ad set |
| `v2-only` | `PUT` | `/ad-publishing/facebook/ads-v2` | Upsert ad |

### `ad-publishing` — 95 operations · Statera: **BRIDGE / S7+MCP**
*S7: CAPI + Google Offline Conversions + Meta Lead Forms native; full Ad Manager via official google-ads-mcp + meta-ads-mcp*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/ad-publishing/facebook/ad-accounts/{adAccountId}` | Delete ad account |
| `v3` | `DELETE` | `/ad-publishing/facebook/ads/{adId}` | Delete ad |
| `v3` | `DELETE` | `/ad-publishing/facebook/adsets/{adSetId}` | Delete ad set |
| `v3` | `DELETE` | `/ad-publishing/facebook/campaigns/{campaignId}` | Delete campaign |
| `v3` | `DELETE` | `/ad-publishing/facebook/custom-audience/{audienceId}` | Delete custom audience |
| `v3` | `DELETE` | `/ad-publishing/facebook/custom-audience/{audienceId}/member` | Remove custom audience member |
| `v3` | `DELETE` | `/ad-publishing/facebook/integration` | Delete Facebook integration |
| `v3` | `DELETE` | `/ad-publishing/facebook/page` | Delete page connection |
| `v3` | `DELETE` | `/ad-publishing/google/ad-accounts/{adAccountId}` | Delete ad account |
| `v3` | `DELETE` | `/ad-publishing/google/conversions/{conversionId}` | Delete conversion |
| `v3` | `DELETE` | `/ad-publishing/google/segments/{segmentId}` | Delete segment |
| `v3` | `DELETE` | `/ad-publishing/linkedin/ad-account` | Delete ad account |
| `v3` | `GET` | `/ad-publishing/facebook/ad-accounts` | Get ad accounts |
| `v3` | `GET` | `/ad-publishing/facebook/ad-accounts/{adAccountId}` | Get ad account details |
| `v3` | `GET` | `/ad-publishing/facebook/campaign/{campaignId}` | Get campaign with linked entities |
| `v3` | `GET` | `/ad-publishing/facebook/campaigns/{campaignId}/publishing-progress` | Get campaign publishing progress |
| `v3` | `GET` | `/ad-publishing/facebook/conversation-forms` | Get conversation forms |
| `v3` | `GET` | `/ad-publishing/facebook/custom-audience` | Get custom audiences |
| `v3` | `GET` | `/ad-publishing/facebook/custom-audience/{audienceId}` | Get custom audience by ID |
| `v3` | `GET` | `/ad-publishing/facebook/entity` | Get entities |
| `v3` | `GET` | `/ad-publishing/facebook/integration` | Get Facebook integration |
| `v3` | `GET` | `/ad-publishing/facebook/lead-form/{leadFormId}` | Get lead form by ID |
| `v3` | `GET` | `/ad-publishing/facebook/me` | Get current Facebook user |
| `v3` | `GET` | `/ad-publishing/facebook/page/{pageId}/forms` | Get page lead forms |
| `v3` | `GET` | `/ad-publishing/facebook/page/{pageId}/instagram` | Get Instagram accounts for page |
| `v3` | `GET` | `/ad-publishing/facebook/pages` | Get Facebook pages |
| `v3` | `GET` | `/ad-publishing/facebook/pixels` | Get conversion pixels |
| `v3` | `GET` | `/ad-publishing/facebook/reporting` | Get reporting data |
| `v3` | `GET` | `/ad-publishing/facebook/reporting/campaign/{campaignId}` | Get campaign reporting |
| `v3` | `GET` | `/ad-publishing/facebook/reporting/list` | Get reporting list |
| `v3` | `GET` | `/ad-publishing/facebook/targeting/search` | Search targeting options |
| `v3` | `GET` | `/ad-publishing/google/ad-accounts` | Get Google ad accounts |
| `v3` | `GET` | `/ad-publishing/google/ad-accounts/{adAccountId}` | Get ad account details |
| `v3` | `GET` | `/ad-publishing/google/ads/{adId}` | Get Google campaign by ID |
| `v3` | `GET` | `/ad-publishing/google/assets` | Get assets |
| `v3` | `GET` | `/ad-publishing/google/audiences` | Get audiences |
| `v3` | `GET` | `/ad-publishing/google/audiences/{audienceId}` | Get audience by ID |
| `v3` | `GET` | `/ad-publishing/google/conversion-goals` | Get conversion goals |
| `v3` | `GET` | `/ad-publishing/google/conversions` | Get conversions |
| `v3` | `GET` | `/ad-publishing/google/conversions/{conversionId}` | Get conversion by ID |
| `v3` | `GET` | `/ad-publishing/google/entity` | Get entities |
| `v3` | `GET` | `/ad-publishing/google/integration` | Get Google integration |
| `v3` | `GET` | `/ad-publishing/google/me` | Get current Google user |
| `v3` | `GET` | `/ad-publishing/google/reporting` | Get reporting data |
| `v3` | `GET` | `/ad-publishing/google/reporting/campaign/{campaignId}` | Get campaign reporting |
| `v3` | `GET` | `/ad-publishing/google/reporting/list` | Get reporting list |
| `v3` | `GET` | `/ad-publishing/google/segments` | Get segments |
| `v3` | `GET` | `/ad-publishing/google/segments/{segmentId}` | Get segment by ID |
| `v3` | `GET` | `/ad-publishing/google/target-interests` | Get target interests |
| `v3` | `GET` | `/ad-publishing/google/targeting/search` | Search targeting options |
| `v3` | `GET` | `/ad-publishing/linkedin/ad-account` | Get ad account details |
| `v3` | `GET` | `/ad-publishing/linkedin/ad-accounts` | Get LinkedIn ad accounts |
| `v3` | `GET` | `/ad-publishing/linkedin/ads/{adId}` | Get ad campaign group |
| `v3` | `GET` | `/ad-publishing/linkedin/integration` | Get LinkedIn integration |
| `v3` | `GET` | `/ad-publishing/linkedin/me` | Get current LinkedIn user |
| `v3` | `GET` | `/ad-publishing/linkedin/reporting` | Get ad analytics |
| `v3` | `GET` | `/ad-publishing/linkedin/reporting/campaign-group/{campaignGroupId}` | Get campaign group reporting |
| `v3` | `GET` | `/ad-publishing/linkedin/reporting/list` | Get reporting list |
| `v3` | `GET` | `/ad-publishing/linkedin/targeting/search` | Search targeting options |
| `v3` | `GET` | `/ad-publishing/linkedin/{accountId}/forms` | Get lead forms |
| `v3` | `PATCH` | `/ad-publishing/linkedin/{adId}/status` | Update ad status |
| `v3` | `POST` | `/ad-publishing/facebook/ads/{adId}/duplicate` | Duplicate ad |
| `v3` | `POST` | `/ad-publishing/facebook/ads/{adId}/pause` | Pause ad |
| `v3` | `POST` | `/ad-publishing/facebook/ads/{adId}/resume` | Resume ad |
| `v3` | `POST` | `/ad-publishing/facebook/adsets/{adSetId}/duplicate` | Duplicate ad set |
| `v3` | `POST` | `/ad-publishing/facebook/adsets/{adSetId}/pause` | Pause ad set |
| `v3` | `POST` | `/ad-publishing/facebook/adsets/{adSetId}/resume` | Resume ad set |
| `v3` | `POST` | `/ad-publishing/facebook/campaigns/{campaignId}/duplicate` | Duplicate campaign |
| `v3` | `POST` | `/ad-publishing/facebook/campaigns/{campaignId}/pause` | Pause campaign |
| `v3` | `POST` | `/ad-publishing/facebook/campaigns/{campaignId}/publish` | Publish campaign |
| `v3` | `POST` | `/ad-publishing/facebook/campaigns/{campaignId}/resume` | Resume campaign |
| `v3` | `POST` | `/ad-publishing/facebook/conversation-forms` | Create conversation form |
| `v3` | `POST` | `/ad-publishing/facebook/integration` | Create Facebook integration |
| `v3` | `POST` | `/ad-publishing/facebook/page/{pageId}/forms` | Create page lead form |
| `v3` | `POST` | `/ad-publishing/google/ads/{adId}/publish` | Publish ad |
| `v3` | `POST` | `/ad-publishing/google/assets` | Upsert assets |
| `v3` | `POST` | `/ad-publishing/google/integration` | Create Google integration |
| `v3` | `POST` | `/ad-publishing/google/keyword-ideas` | Get keyword ideas |
| `v3` | `POST` | `/ad-publishing/google/segments/offline-user-list-job` | Create offline user list job |
| `v3` | `POST` | `/ad-publishing/linkedin/ads/{adId}/publish` | Publish ad campaign group |
| `v3` | `POST` | `/ad-publishing/linkedin/integration` | Create LinkedIn integration |
| `v3` | `POST` | `/ad-publishing/linkedin/{accountId}/form` | Create lead form |
| `v3` | `PUT` | `/ad-publishing/facebook/ads` | Upsert ad |
| `v3` | `PUT` | `/ad-publishing/facebook/adsets` | Upsert adset |
| `v3` | `PUT` | `/ad-publishing/facebook/campaigns` | Upsert campaign |
| `v3` | `PUT` | `/ad-publishing/facebook/custom-audience/{audienceId}` | Update custom audience |
| `v3` | `PUT` | `/ad-publishing/facebook/custom-audience/{audienceId}/member` | Add custom audience member |
| `v3` | `PUT` | `/ad-publishing/facebook/custom-audience/{audienceId}/member/batch` | Batch update audience members |
| `v3` | `PUT` | `/ad-publishing/facebook/page/default` | Set default page |
| `v3` | `PUT` | `/ad-publishing/facebook/pixels` | Upsert conversion pixel |
| `v3` | `PUT` | `/ad-publishing/google/ads` | Upsert Google campaign |
| `v3` | `PUT` | `/ad-publishing/google/audiences` | Upsert audience |
| `v3` | `PUT` | `/ad-publishing/google/conversions` | Upsert conversion |
| `v3` | `PUT` | `/ad-publishing/google/segments` | Upsert segment |
| `v3` | `PUT` | `/ad-publishing/linkedin/ads` | Upsert ad campaign group |

### `affiliate-manager` — 4 operations · Statera: **SLICE S8**
*Referral codes on Attribution Vault + AP commission ledger line*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/affiliate-manager/{locationId}/affiliates` | List Affiliates |
| `v3` | `GET` | `/affiliate-manager/{locationId}/affiliates/{affiliateId}` | Get Affiliate |
| `v3` | `GET` | `/affiliate-manager/{locationId}/commissions` | List Commissions |
| `v3` | `GET` | `/affiliate-manager/{locationId}/payouts` | List Payouts |

### `agent-studio` — 11 operations · Statera: **BUILT (MCP)**
*Statera MCP + Lean-proved AgentGate (no proprietary cloud agent runtime)*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/agent-studio/agent/{agentId}` | Delete Agent |
| `v3` | `GET` | `/agent-studio/agent` | List Agents |
| `v3` | `GET` | `/agent-studio/agent/{agentId}` | Get Agent |
| `v3` | `GET` | `/agent-studio/public-api/agents` | List Agents (Deprecated) |
| `v3` | `GET` | `/agent-studio/public-api/agents/{agentId}` | Get Agent (Deprecated) |
| `v3` | `PATCH` | `/agent-studio/agent/versions/{versionId}` | Update Agent |
| `v3` | `PATCH` | `/agent-studio/agent/{agentId}` | Update Agent Metadata |
| `v3` | `POST` | `/agent-studio/agent` | Create Agent |
| `v3` | `POST` | `/agent-studio/agent/versions/{versionId}/publish` | Promote to Production |
| `v3` | `POST` | `/agent-studio/agent/{agentId}/execute` | Execute Agent |
| `v3` | `POST` | `/agent-studio/public-api/agents/{agentId}/execute` | Execute Agent (Deprecated) |

### `associations` — 10 operations · Statera: **SLICE S8**
*Generic typed object_relations table*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/associations/relations/{relationId}` | Delete Relation |
| `v3` | `DELETE` | `/associations/{associationId}` | Delete Association |
| `v3` | `GET` | `/associations/` | Get all associations for a sub-account / location |
| `v3` | `GET` | `/associations/key/{key_name}` | Get association key by key name |
| `v3` | `GET` | `/associations/objectKey/{objectKey}` | Get association by object keys |
| `v3` | `GET` | `/associations/relations/{recordId}` | Get all relations By record Id |
| `v3` | `GET` | `/associations/{associationId}` | Get association by ID |
| `v3` | `POST` | `/associations/` | Create Association |
| `v3` | `POST` | `/associations/relations` | Create Relation for you associated entities. |
| `v3` | `PUT` | `/associations/{associationId}` | Update Association By Id |

### `blogs` — 7 operations · Statera: **DELEGATE**
*Static/Astro/Ghost/Writebook sibling*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/blogs/authors` | Get all authors |
| `v3` | `GET` | `/blogs/categories` | Get all categories |
| `v3` | `GET` | `/blogs/posts/all` | Get Blog posts by Blog ID |
| `v3` | `GET` | `/blogs/posts/url-slug-exists` | Check url slug |
| `v3` | `GET` | `/blogs/site/all` | Get Blogs by Location ID |
| `v3` | `POST` | `/blogs/posts` | Create Blog Post |
| `v3` | `PUT` | `/blogs/posts/{postId}` | Update Blog Post |

### `brand-boards` — 11 operations · Statera: **SLICE S8**
*Tiny brand_profile table feeding invoices/emails/UI*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/brand-boards/locations/{locationId}/brand-voices/{brandVoiceId}` | Delete Brand Voice |
| `v3` | `DELETE` | `/brand-boards/{locationId}/{id}` | Delete a Brand Board |
| `v3` | `GET` | `/brand-boards/locations/{locationId}/brand-voices` | List Brand Voices |
| `v3` | `GET` | `/brand-boards/locations/{locationId}/brand-voices/{brandVoiceId}` | Get Brand Voice |
| `v3` | `GET` | `/brand-boards/{locationId}` | Get Brand Boards |
| `v3` | `GET` | `/brand-boards/{locationId}/{id}` | Get Brand Board |
| `v3` | `PATCH` | `/brand-boards/locations/{locationId}/brand-voices/{brandVoiceId}` | Update Brand Voice |
| `v3` | `PATCH` | `/brand-boards/{locationId}/{id}` | Update a Brand Board |
| `v3` | `POST` | `/brand-boards/` | Create a new brand board |
| `v3` | `POST` | `/brand-boards/locations/{locationId}/brand-voices` | Create Brand Voice |
| `v3` | `POST` | `/brand-boards/locations/{locationId}/brand-voices/{brandVoiceId}/default` | Set Default Brand Voice |

### `businesses` — 5 operations · Statera: **BUILT (S1-S6)**
*Partners/B2B organizations + company links*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/businesses/{businessId}` | Delete Business |
| `v3` | `GET` | `/businesses/` | Get Businesses by Location |
| `v3` | `GET` | `/businesses/{businessId}` | Get Business |
| `v3` | `POST` | `/businesses/` | Create Business |
| `v3` | `PUT` | `/businesses/{businessId}` | Update Business |

### `calendars` — 59 operations · Statera: **BUILT+S8**
*S5/S6: Lean-proved half-open reservations; S8: availability slots + Google/CalDAV 2-way sync*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/calendars/appointments/{appointmentId}/notes/{noteId}` | Delete Note |
| `v3` | `DELETE` | `/calendars/events/{eventId}` | Delete Event |
| `v3` | `DELETE` | `/calendars/groups/{groupId}` | Delete Group |
| `v3` | `DELETE` | `/calendars/resources/{resourceType}/{id}` | Delete Calendar Resource |
| `v3` | `DELETE` | `/calendars/schedules/{id}` | Delete user availability schedule |
| `v3` | `DELETE` | `/calendars/schedules/{id}/associations/{calendarId}` | Remove user availability schedule from a calendar |
| `v3` | `DELETE` | `/calendars/services/bookings/{bookingId}` | Delete Service Booking |
| `v3` | `DELETE` | `/calendars/services/catalog/{serviceId}` | Delete Service |
| `v3` | `DELETE` | `/calendars/services/locations/{serviceLocationId}` | Delete Service Location |
| `v3` | `DELETE` | `/calendars/{calendarId}` | Delete Calendar |
| `v3` | `DELETE` | `/calendars/{calendarId}/notifications/{notificationId}` | Delete Notification |
| `v3` | `GET` | `/calendars/` | Get Calendars |
| `v3` | `GET` | `/calendars/appointments/{appointmentId}/notes` | Get Notes |
| `v3` | `GET` | `/calendars/blocked-slots` | Get Blocked Slots |
| `v3` | `GET` | `/calendars/events` | Get Calendar Events |
| `v3` | `GET` | `/calendars/events/appointments/{eventId}` | Get Appointment |
| `v3` | `GET` | `/calendars/groups` | Get Groups |
| `v3` | `GET` | `/calendars/resources/{resourceType}` | List Calendar Resources |
| `v3` | `GET` | `/calendars/resources/{resourceType}/{id}` | Get Calendar Resource |
| `v3` | `GET` | `/calendars/schedules/event-calendar/{calendarId}` | Get event calendar availability schedule |
| `v3` | `GET` | `/calendars/schedules/search` | List user availability schedule |
| `v3` | `GET` | `/calendars/schedules/{id}` | Get user availability schedule |
| `v3` | `GET` | `/calendars/services/bookings` | Get Service Bookings |
| `v3` | `GET` | `/calendars/services/bookings/{bookingId}` | Get Service Booking by ID |
| `v3` | `GET` | `/calendars/services/catalog` | Get Services |
| `v3` | `GET` | `/calendars/services/catalog/{serviceId}` | Get Service by ID |
| `v3` | `GET` | `/calendars/services/locations` | Get Service Locations |
| `v3` | `GET` | `/calendars/services/locations/{serviceLocationId}` | Get Service Location by ID |
| `v3` | `GET` | `/calendars/{calendarId}` | Get Calendar |
| `v3` | `GET` | `/calendars/{calendarId}/free-slots` | Get Free Slots |
| `v3` | `GET` | `/calendars/{calendarId}/notifications` | Get notifications |
| `v3` | `GET` | `/calendars/{calendarId}/notifications/{notificationId}` | Get notification |
| `v3` | `POST` | `/calendars/` | Create Calendar |
| `v3` | `POST` | `/calendars/appointments/{appointmentId}/notes` | Create Note |
| `v3` | `POST` | `/calendars/events/appointments` | Create appointment |
| `v3` | `POST` | `/calendars/events/block-slots` | Create Block Slot |
| `v3` | `POST` | `/calendars/groups` | Create Calendar Group |
| `v3` | `POST` | `/calendars/groups/validate-slug` | Validate group slug |
| `v3` | `POST` | `/calendars/resources/{resourceType}` | Create Calendar Resource |
| `v3` | `POST` | `/calendars/schedules` | Create user availability schedule |
| `v3` | `POST` | `/calendars/schedules/event-calendar/{calendarId}` | Create event calendar availability schedule |
| `v3` | `POST` | `/calendars/services/bookings` | Create Service Booking |
| `v3` | `POST` | `/calendars/services/catalog` | Create Service |
| `v3` | `POST` | `/calendars/services/locations` | Create Service Location |
| `v3` | `POST` | `/calendars/{calendarId}/notifications` | Create notification |
| `v3` | `PUT` | `/calendars/appointments/{appointmentId}/notes/{noteId}` | Update Note |
| `v3` | `PUT` | `/calendars/events/appointments/{eventId}` | Update Appointment |
| `v3` | `PUT` | `/calendars/events/block-slots/{eventId}` | Update Block Slot |
| `v3` | `PUT` | `/calendars/groups/{groupId}` | Update Group |
| `v3` | `PUT` | `/calendars/groups/{groupId}/status` | Disable Group |
| `v3` | `PUT` | `/calendars/resources/{resourceType}/{id}` | Update Calendar Resource |
| `v3` | `PUT` | `/calendars/schedules/event-calendar/{calendarId}` | Update event calendar availability schedule |
| `v3` | `PUT` | `/calendars/schedules/{id}` | Update user availability schedule |
| `v3` | `PUT` | `/calendars/schedules/{id}/associations/{calendarId}` | Apply user availability schedule to a calendar |
| `v3` | `PUT` | `/calendars/services/bookings/{bookingId}` | Update Service Booking |
| `v3` | `PUT` | `/calendars/services/catalog/{serviceId}` | Update Service |
| `v3` | `PUT` | `/calendars/services/locations/{serviceLocationId}` | Update Service Location |
| `v3` | `PUT` | `/calendars/{calendarId}` | Update Calendar |
| `v3` | `PUT` | `/calendars/{calendarId}/notifications/{notificationId}` | Update notification |

### `campaigns` — 1 operations · Statera: **OMIT (LEGACY)**
*Legacy v1 drip campaigns superseded by Workflows*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/campaigns/` | Get Campaigns |

### `chat-widget` — 8 operations · Statera: **SLICE S7**
*Tiny <4 KB zero-dep webchat/callback snippet feeding Unified Inbox*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/chat-widget/{locationId}/{id}` | Delete Chat Widget |
| `v3` | `GET` | `/chat-widget/data/{locationId}/{id}` | Get Chat Widget |
| `v3` | `GET` | `/chat-widget/list` | List Chat Widgets |
| `v3` | `GET` | `/chat-widget/public/config/{id}` | Get Widget Config |
| `v3` | `PATCH` | `/chat-widget/data/{locationId}/{id}` | Patch Chat Widget |
| `v3` | `POST` | `/chat-widget/` | Create Chat Widget |
| `v3` | `POST` | `/chat-widget/clone` | Clone Chat Widget |
| `v3` | `PUT` | `/chat-widget/data/{locationId}/{id}` | Update Chat Widget |

### `companies` — 1 operations · Statera: **BUILT (S1)**
*Multi-company tenant root*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/companies/{companyId}` | Get Company |

### `contacts` — 33 operations · Statera: **BUILT+S7**
*S6: Dedup/DND/DSGVO/tags/GHL import; S7: 18-field Attribution Vault + 6-ch DND; S8: Smart Lists*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/contacts/{contactId}` | Delete Contact |
| `v3` | `DELETE` | `/contacts/{contactId}/campaigns/remove-all` | Remove Contact From Every Campaign |
| `v2-only` | `DELETE` | `/contacts/{contactId}/campaigns/removeAll` | Remove Contact From Every Campaign |
| `v3` | `DELETE` | `/contacts/{contactId}/campaigns/{campaignId}` | Remove Contact From Campaign |
| `v3` | `DELETE` | `/contacts/{contactId}/followers` | Remove Followers |
| `v3` | `DELETE` | `/contacts/{contactId}/notes/{id}` | Delete Note |
| `v3` | `DELETE` | `/contacts/{contactId}/tags` | Remove Tags |
| `v3` | `DELETE` | `/contacts/{contactId}/tasks/{taskId}` | Delete Task |
| `v3` | `DELETE` | `/contacts/{contactId}/workflow/{workflowId}` | Delete Contact from Workflow |
| `v2-only` | `GET` | `/contacts/` | Get Contacts |
| `v3` | `GET` | `/contacts/business/{businessId}` | Get Contacts By BusinessId |
| `v3` | `GET` | `/contacts/search/duplicate` | Get Duplicate Contact |
| `v3` | `GET` | `/contacts/{contactId}` | Get Contact |
| `v3` | `GET` | `/contacts/{contactId}/appointments` | Get Appointments for Contact |
| `v3` | `GET` | `/contacts/{contactId}/notes` | Get All Notes |
| `v3` | `GET` | `/contacts/{contactId}/notes/{id}` | Get Note |
| `v3` | `GET` | `/contacts/{contactId}/tasks` | Get all Tasks |
| `v3` | `GET` | `/contacts/{contactId}/tasks/{taskId}` | Get Task |
| `v3` | `POST` | `/contacts/` | Create Contact |
| `v3` | `POST` | `/contacts/bulk/business` | Add/Remove Contacts From Business |
| `v3` | `POST` | `/contacts/bulk/tags/update/{type}` | Update Contacts Tags |
| `v3` | `POST` | `/contacts/search` | Search Contacts |
| `v3` | `POST` | `/contacts/upsert` | Upsert Contact |
| `v3` | `POST` | `/contacts/{contactId}/campaigns/{campaignId}` | Add Contact to Campaign |
| `v3` | `POST` | `/contacts/{contactId}/followers` | Add Followers |
| `v3` | `POST` | `/contacts/{contactId}/notes` | Create Note |
| `v3` | `POST` | `/contacts/{contactId}/tags` | Add Tags |
| `v3` | `POST` | `/contacts/{contactId}/tasks` | Create Task |
| `v3` | `POST` | `/contacts/{contactId}/workflow/{workflowId}` | Add Contact to Workflow |
| `v3` | `PUT` | `/contacts/{contactId}` | Update Contact |
| `v3` | `PUT` | `/contacts/{contactId}/notes/{id}` | Update Note |
| `v3` | `PUT` | `/contacts/{contactId}/tasks/{taskId}` | Update Task |
| `v3` | `PUT` | `/contacts/{contactId}/tasks/{taskId}/completed` | Update Task Completed |

### `conversation-ai` — 12 operations · Statera: **BUILT (MCP)**
*Any LLM drives Statera via MCP + AgentGate hard spend/escalation proofs*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/conversation-ai/agents/{agentId}` | Delete Agent |
| `v3` | `DELETE` | `/conversation-ai/agents/{agentId}/actions/{actionId}` | Remove Action from Agent |
| `v3` | `GET` | `/conversation-ai/agents/search` | Search Agents |
| `v3` | `GET` | `/conversation-ai/agents/{agentId}` | Get Agent |
| `v3` | `GET` | `/conversation-ai/agents/{agentId}/actions/list` | List Actions for an Agent |
| `v3` | `GET` | `/conversation-ai/agents/{agentId}/actions/{actionId}` | Get Action by ID |
| `v3` | `GET` | `/conversation-ai/generations` | Get the generation details |
| `v3` | `PATCH` | `/conversation-ai/agents/{agentId}/followup-settings` | Update Followup Settings |
| `v3` | `POST` | `/conversation-ai/agents` | Create an Agent |
| `v3` | `POST` | `/conversation-ai/agents/{agentId}/actions` | Attach Action to Agent |
| `v3` | `PUT` | `/conversation-ai/agents/{agentId}` | Update Agent |
| `v3` | `PUT` | `/conversation-ai/agents/{agentId}/actions/{actionId}` | Update Action |

### `conversations` — 30 operations · Statera: **SLICE S7**
*Unified Omnichannel Inbox (Email/SMS/WhatsApp/FB/IG/GBP/WebChat/Reviews) + review-reply*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/conversations/messages/email/{emailMessageId}/schedule` | Cancel a scheduled email message. |
| `v3` | `DELETE` | `/conversations/messages/{messageId}/schedule` | Cancel a scheduled message. |
| `v3` | `DELETE` | `/conversations/{conversationId}` | Delete Conversation |
| `v3` | `GET` | `/conversations/locations/{locationId}/messages/{messageId}/transcription` | Get transcription by Message ID |
| `v3` | `GET` | `/conversations/locations/{locationId}/messages/{messageId}/transcription/download` | Download transcription by Message ID |
| `v3` | `GET` | `/conversations/messages/email/{id}` | Get email by Id |
| `v3` | `GET` | `/conversations/messages/export` | Export messages by location ID |
| `v3` | `GET` | `/conversations/messages/{id}` | Get message by message id |
| `v3` | `GET` | `/conversations/messages/{messageId}/locations/{locationId}/recording` | Get Recording by Message ID |
| `v2-only` | `GET` | `/conversations/preferences/custom-subtypes` | Get All Custom Subtypes |
| `v2-only` | `GET` | `/conversations/preferences/unsubscriptions/status` | Get Contact Unsubscription Status |
| `v3` | `GET` | `/conversations/search` | Search Conversations |
| `v3` | `GET` | `/conversations/{conversationId}` | Get Conversation |
| `v3` | `GET` | `/conversations/{conversationId}/messages` | Get messages by conversation id |
| `v3` | `POST` | `/conversations/` | Create Conversation |
| `v3` | `POST` | `/conversations/messages` | Send a new message |
| `v3` | `POST` | `/conversations/messages/inbound` | Add an inbound message |
| `v3` | `POST` | `/conversations/messages/outbound` | Add an external outbound call |
| `v3` | `POST` | `/conversations/messages/review-reply` | Send a review reply to Google My Business |
| `v3` | `POST` | `/conversations/messages/upload` | Upload file attachments |
| `v3` | `POST` | `/conversations/messages/upload/complete` | Complete file upload |
| `v3` | `POST` | `/conversations/messages/upload/initiate` | Initiate file upload to GCS |
| `v2-only` | `POST` | `/conversations/preferences/custom-subtypes` | Create Custom Subtype |
| `v2-only` | `POST` | `/conversations/preferences/unsubscriptions/user-change` | User Subscription Change |
| `v3` | `POST` | `/conversations/providers/live-chat/typing` | Agent/Ai-Bot is typing a message indicator for live chat |
| `v3` | `PUT` | `/conversations/messages/email/{id}/status` | Update email message status |
| `v3` | `PUT` | `/conversations/messages/{messageId}/attachments` | Add message attachments |
| `v3` | `PUT` | `/conversations/messages/{messageId}/status` | Update message status |
| `v2-only` | `PUT` | `/conversations/preferences/custom-subtypes/{id}` | Update Custom Subtype |
| `v3` | `PUT` | `/conversations/{conversationId}` | Update Conversation |

### `courses` — 1 operations · Statera: **DELEGATE**
*Writebook / dedicated LMS sibling*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `POST` | `/courses/courses-exporter/public/import` | Import Courses |

### `custom-fields` — 8 operations · Statera: **SLICE S8**
*Typed custom field definitions & folders*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/custom-fields/folder/{id}` | Delete Custom Field Folder |
| `v3` | `DELETE` | `/custom-fields/{id}` | Delete Custom Field By Id |
| `v3` | `GET` | `/custom-fields/object-key/{objectKey}` | Get Custom Fields By Object Key |
| `v3` | `GET` | `/custom-fields/{id}` | Get Custom Field / Folder By Id |
| `v3` | `POST` | `/custom-fields/` | Create Custom Field |
| `v3` | `POST` | `/custom-fields/folder` | Create Custom Field Folder |
| `v3` | `PUT` | `/custom-fields/folder/{id}` | Update Custom Field Folder Name |
| `v3` | `PUT` | `/custom-fields/{id}` | Update Custom Field By Id |

### `custom-menus` — 5 operations · Statera: **OMIT**
*White-label agency iframe sidebar*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/custom-menus/{customMenuId}` | Delete Custom Menu Link |
| `v3` | `GET` | `/custom-menus/` | Get Custom Menu Links |
| `v3` | `GET` | `/custom-menus/{customMenuId}` | Get Custom Menu Link |
| `v3` | `POST` | `/custom-menus/` | Create Custom Menu Link |
| `v3` | `PUT` | `/custom-menus/{customMenuId}` | Update Custom Menu Link |

### `email-isv` — 1 operations · Statera: **SLICE S8**
*Free DNS MX/SPF/DKIM/DMARC verifier (no per-lookup markup)*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `POST` | `/email/verify` | Email Verification |

### `emails` — 23 operations · Statera: **BUILT+DELEGATE**
*Transactional templates native; bulk newsletters -> Listmonk*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v2-only` | `DELETE` | `/emails/builder/{locationId}/{templateId}` | Delete a template |
| `v3` | `DELETE` | `/emails/locations/{locationId}/campaigns/emails/{campaignId}` | Delete Campaign |
| `v3` | `DELETE` | `/emails/locations/{locationId}/templates/{templateId}` | Delete a template |
| `v2-only` | `GET` | `/emails/builder` | Fetch email templates |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/bulk-actions` | List Bulk Action Campaigns |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/bulk-actions/{campaignId}` | Get Bulk Action Campaign by ID |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/emails` | List Email Campaigns |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/emails/{campaignId}` | Get Email Campaign by ID |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/stats/{source}/{sourceId}` | Get Campaign Statistics |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/workflows` | List Workflow Campaigns |
| `v3` | `GET` | `/emails/locations/{locationId}/campaigns/workflows/{campaignId}` | Get Workflow Campaign by ID |
| `v3` | `GET` | `/emails/locations/{locationId}/templates` | List templates |
| `v3` | `GET` | `/emails/locations/{locationId}/templates/{templateId}` | Get Email Template by ID |
| `v2-only` | `GET` | `/emails/schedule` | Get Campaigns |
| `v3` | `PATCH` | `/emails/locations/{locationId}/campaigns/emails/{campaignId}` | Update Email Campaign |
| `v3` | `PATCH` | `/emails/locations/{locationId}/templates/{templateId}` | Update an email template |
| `v2-only` | `POST` | `/emails/builder` | Create a new template |
| `v2-only` | `POST` | `/emails/builder/data` | Update a template |
| `v3` | `POST` | `/emails/locations/{locationId}/campaigns/emails` | Create Email Campaign |
| `v3` | `POST` | `/emails/locations/{locationId}/campaigns/emails/{campaignId}/schedule` | Schedule Campaign |
| `v3` | `POST` | `/emails/locations/{locationId}/templates` | Create an email template |
| `v3` | `POST` | `/emails/locations/{locationId}/templates/folders` | Create a template folder |
| `v3` | `POST` | `/emails/locations/{locationId}/templates/import` | Import an email template |

### `forms` — 3 operations · Statera: **BUILT+S7**
*Zero-JS HTML forms + embeddable UTM/click-ID capture*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/forms/` | Get Forms |
| `v3` | `GET` | `/forms/submissions` | Get Forms Submissions |
| `v3` | `POST` | `/forms/upload-custom-files` | Upload files to custom fields |

### `funnels` — 7 operations · Statera: **S7+DELEGATE**
*S7: URL redirects + tracking snippet; skip drag-drop WYSIWYG page builder*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/funnels/lookup/redirect/{id}` | Delete Redirect By Id |
| `v3` | `GET` | `/funnels/funnel/list` | Fetch List of Funnels |
| `v3` | `GET` | `/funnels/lookup/redirect/list` | Fetch List of Redirects |
| `v3` | `GET` | `/funnels/page` | Fetch list of funnel pages |
| `v3` | `GET` | `/funnels/page/count` | Fetch count of funnel pages |
| `v3` | `PATCH` | `/funnels/lookup/redirect/{id}` | Update Redirect By Id |
| `v3` | `POST` | `/funnels/lookup/redirect` | Create Redirect |

### `invoices` — 42 operations · Statera: **BUILT (S1-S5)**
*Surpasses GHL: double-entry GL, SKR03/04, GoBD, XRechnung 3.0 XML, BSI TSE POS*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/invoices/estimate/template/{templateId}` | Delete Estimate Template |
| `v3` | `DELETE` | `/invoices/estimate/{estimateId}` | Delete Estimate |
| `v3` | `DELETE` | `/invoices/schedule/{scheduleId}` | Delete schedule |
| `v3` | `DELETE` | `/invoices/template/{templateId}` | Delete template |
| `v3` | `DELETE` | `/invoices/{invoiceId}` | Delete invoice |
| `v3` | `GET` | `/invoices/` | List invoices |
| `v3` | `GET` | `/invoices/estimate/list` | List Estimates |
| `v3` | `GET` | `/invoices/estimate/number/generate` | Generate Estimate Number |
| `v3` | `GET` | `/invoices/estimate/template` | List Estimate Templates |
| `v3` | `GET` | `/invoices/estimate/template/preview` | Preview Estimate Template |
| `v3` | `GET` | `/invoices/generate-invoice-number` | Generate Invoice Number |
| `v3` | `GET` | `/invoices/schedule` | List schedules |
| `v3` | `GET` | `/invoices/schedule/{scheduleId}` | Get an schedule |
| `v3` | `GET` | `/invoices/settings` | Get Invoice Settings |
| `v3` | `GET` | `/invoices/template` | List templates |
| `v3` | `GET` | `/invoices/template/{templateId}` | Get an template |
| `v3` | `GET` | `/invoices/{invoiceId}` | Get invoice |
| `v3` | `PATCH` | `/invoices/estimate/stats/last-visited-at` | Update estimate last visited at |
| `v3` | `PATCH` | `/invoices/stats/last-visited-at` | Update invoice last visited at |
| `v3` | `PATCH` | `/invoices/template/{templateId}/late-fees-configuration` | Update template late fees configuration |
| `v3` | `PATCH` | `/invoices/template/{templateId}/payment-methods-configuration` | Update template late fees configuration |
| `v3` | `PATCH` | `/invoices/{invoiceId}/late-fees-configuration` | Update invoice late fees configuration |
| `v3` | `POST` | `/invoices/` | Create Invoice |
| `v3` | `POST` | `/invoices/estimate` | Create New Estimate |
| `v3` | `POST` | `/invoices/estimate/template` | Create Estimate Template |
| `v3` | `POST` | `/invoices/estimate/{estimateId}/invoice` | Create Invoice from Estimate |
| `v3` | `POST` | `/invoices/estimate/{estimateId}/send` | Send Estimate |
| `v3` | `POST` | `/invoices/schedule` | Create Invoice Schedule |
| `v3` | `POST` | `/invoices/schedule/{scheduleId}/auto-payment` | Manage Auto payment for an schedule invoice |
| `v3` | `POST` | `/invoices/schedule/{scheduleId}/cancel` | Cancel an scheduled invoice |
| `v3` | `POST` | `/invoices/schedule/{scheduleId}/schedule` | Schedule an schedule invoice |
| `v3` | `POST` | `/invoices/schedule/{scheduleId}/updateAndSchedule` | Update scheduled recurring invoice |
| `v3` | `POST` | `/invoices/template` | Create template |
| `v3` | `POST` | `/invoices/text2pay` | Create & Send |
| `v3` | `POST` | `/invoices/{invoiceId}/record-payment` | Record a manual payment for an invoice |
| `v3` | `POST` | `/invoices/{invoiceId}/send` | Send invoice |
| `v3` | `POST` | `/invoices/{invoiceId}/void` | Void invoice |
| `v3` | `PUT` | `/invoices/estimate/template/{templateId}` | Update Estimate Template |
| `v3` | `PUT` | `/invoices/estimate/{estimateId}` | Update Estimate |
| `v3` | `PUT` | `/invoices/schedule/{scheduleId}` | Update schedule |
| `v3` | `PUT` | `/invoices/template/{templateId}` | Update template |
| `v3` | `PUT` | `/invoices/{invoiceId}` | Update invoice |

### `knowledge-base` — 14 operations · Statera: **SLICE S8**
*Local SQLite FTS5 knowledge base + MCP tool*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/knowledge-bases/crawler` | Delete trained pages |
| `v3` | `DELETE` | `/knowledge-bases/faqs/{id}` | Delete an existing knowledge base FAQ |
| `v3` | `DELETE` | `/knowledge-bases/{knowledgeBaseId}` | Delete a knowledge base |
| `v3` | `GET` | `/knowledge-bases/` | Get all knowledge bases for a location by location Id (paginated) |
| `v3` | `GET` | `/knowledge-bases/crawler` | Get all trained page links by knowledge base |
| `v3` | `GET` | `/knowledge-bases/crawler/status` | Get crawling status for the latest operation |
| `v3` | `GET` | `/knowledge-bases/faqs` | Get all FAQs by knowledge base with pagination support |
| `v3` | `GET` | `/knowledge-bases/{knowledgeBaseId}` | Get knowledge base by ID |
| `v3` | `POST` | `/knowledge-bases/` | Create a new knowledge base (max 15 knowledge bases per location) |
| `v3` | `POST` | `/knowledge-bases/crawler` | Start crawling and discover pages for training |
| `v3` | `POST` | `/knowledge-bases/crawler/train` | Train discovered website pages and ingest into the knowledge base |
| `v3` | `POST` | `/knowledge-bases/faqs` | Create a new FAQ inside knowledge base |
| `v3` | `PUT` | `/knowledge-bases/faqs/{id}` | Update an existing knowledge base FAQ |
| `v3` | `PUT` | `/knowledge-bases/{id}` | Update a knowledge base |

### `links` — 6 operations · Statera: **SLICE S7**
*Trigger Links (/r/:slug) logging click attribution + firing workflows*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/links/{linkId}` | Delete Link |
| `v3` | `GET` | `/links/` | Get Links |
| `v3` | `GET` | `/links/id/{linkId}` | Get Link by ID |
| `v3` | `GET` | `/links/search` | Search Trigger Links |
| `v3` | `POST` | `/links/` | Create Link |
| `v3` | `PUT` | `/links/{linkId}` | Update Link |

### `locations` — 32 operations · Statera: **BUILT+S8**
*Multi-company config, custom values, tags, templates, permissions*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/locations/{locationId}` | Delete Sub-Account (Formerly Location) |
| `v3` | `DELETE` | `/locations/{locationId}/customFields/{id}` | Delete Custom Field |
| `v3` | `DELETE` | `/locations/{locationId}/customValues/{id}` | Delete Custom Value |
| `v3` | `DELETE` | `/locations/{locationId}/recurring-tasks/{id}` | Delete Recurring Task |
| `v3` | `DELETE` | `/locations/{locationId}/tags/{tagId}` | Delete tag |
| `v3` | `DELETE` | `/locations/{locationId}/templates/{id}` | DELETE an email/sms template |
| `v3` | `GET` | `/locations/search` | Search |
| `v3` | `GET` | `/locations/{locationId}` | Get Sub-Account (Formerly Location) |
| `v3` | `GET` | `/locations/{locationId}/conversationChannels/{type}` | Get Conversation Channel |
| `v3` | `GET` | `/locations/{locationId}/customFields` | Get Custom Fields |
| `v3` | `GET` | `/locations/{locationId}/customFields/{id}` | Get Custom Field |
| `v3` | `GET` | `/locations/{locationId}/customValues` | Get Custom Values |
| `v3` | `GET` | `/locations/{locationId}/customValues/{id}` | Get Custom Value |
| `v3` | `GET` | `/locations/{locationId}/permissions` | Get Permissions |
| `v3` | `GET` | `/locations/{locationId}/recurring-tasks/{id}` | Get Recurring Task By Id |
| `v3` | `GET` | `/locations/{locationId}/tags` | Get Tags |
| `v3` | `GET` | `/locations/{locationId}/tags/{tagId}` | Get tag by id |
| `v3` | `GET` | `/locations/{locationId}/templates` | GET all or email/sms templates |
| `v3` | `GET` | `/locations/{locationId}/timezones` | Fetch Timezones |
| `v3` | `POST` | `/locations/` | Create Sub-Account (Formerly Location) |
| `v3` | `POST` | `/locations/{locationId}/customFields` | Create Custom Field |
| `v3` | `POST` | `/locations/{locationId}/customFields/upload` | Uploads File to customFields |
| `v3` | `POST` | `/locations/{locationId}/customValues` | Create Custom Value |
| `v3` | `POST` | `/locations/{locationId}/recurring-tasks` | Create Recurring Task |
| `v3` | `POST` | `/locations/{locationId}/tags` | Create Tag |
| `v3` | `POST` | `/locations/{locationId}/tasks/search` | Task Search Filter |
| `v3` | `PUT` | `/locations/{locationId}` | Put Sub-Account (Formerly Location) |
| `v3` | `PUT` | `/locations/{locationId}/customFields/{id}` | Update Custom Field |
| `v3` | `PUT` | `/locations/{locationId}/customValues/{id}` | Update Custom Value |
| `v3` | `PUT` | `/locations/{locationId}/permissions` | Update Permissions |
| `v3` | `PUT` | `/locations/{locationId}/recurring-tasks/{id}` | Update Recurring Task |
| `v3` | `PUT` | `/locations/{locationId}/tags/{tagId}` | Update tag |

### `marketplace` — 9 operations · Statera: **OMIT**
*Closed app billing/wallet — replaced by MIT/Apache plugins + Pons static gate*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/marketplace/app/{appId}/installations` | Uninstall an application |
| `v3` | `DELETE` | `/marketplace/billing/charges/{chargeId}` | Delete a wallet charge |
| `v3` | `GET` | `/marketplace/app/{appId}/installations` | Get Installer Details |
| `v3` | `GET` | `/marketplace/app/{appId}/rebilling-config/location/{locationId}` | Get rebilling config for an app subscription and usage plans |
| `v3` | `GET` | `/marketplace/billing/charges` | Get all wallet charges |
| `v3` | `GET` | `/marketplace/billing/charges/has-funds` | Check if account has sufficient funds |
| `v3` | `GET` | `/marketplace/billing/charges/{chargeId}` | Get specific wallet charge details |
| `v3` | `POST` | `/marketplace/billing/charges` | Create a new wallet charge |
| `v3` | `POST` | `/marketplace/external-auth/migration` | Migrate external authentication connection |

### `medias` — 7 operations · Statera: **SLICE S8**
*Content-addressed media files under APP_DATA_DIR/media*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/medias/{id}` | Delete File or Folder |
| `v3` | `GET` | `/medias/files` | Get List of Files/ Folders |
| `v3` | `POST` | `/medias/folder` | Create Folder |
| `v3` | `POST` | `/medias/upload-file` | Upload File into Media Storage |
| `v3` | `POST` | `/medias/{id}` | Update File/ Folder |
| `v3` | `PUT` | `/medias/delete-files` | Bulk Delete / Trash Files or Folders |
| `v3` | `PUT` | `/medias/update-files` | Bulk Update Files/ Folders |

### `oauth` — 5 operations · Statera: **SLICE S7/S8**
*Standard OAuth 2.1 PKCE for Meta/Google connectors*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/oauth/installed-locations` | Get Location where app is installed |
| `v2-only` | `GET` | `/oauth/installedLocations` | Get Location where app is installed |
| `v3` | `POST` | `/oauth/location-token` | Get Location Access Token from Agency Token |
| `v2-only` | `POST` | `/oauth/locationToken` | Get Location Access Token from Agency Token |
| `v3` | `POST` | `/oauth/token` | Get Access Token |

### `objects` — 9 operations · Statera: **SLICE S8**
*Custom objects + JSON-schema validated records*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/objects/{schemaKey}/records/{id}` | Delete Record |
| `v3` | `GET` | `/objects/` | Get all objects for a location |
| `v3` | `GET` | `/objects/{key}` | Get Object Schema by key / id |
| `v3` | `GET` | `/objects/{schemaKey}/records/{id}` | Get Record By Id |
| `v3` | `POST` | `/objects/` | Create Custom Object |
| `v3` | `POST` | `/objects/{schemaKey}/records` | Create Record |
| `v3` | `POST` | `/objects/{schemaKey}/records/search` | Search Object Records |
| `v3` | `PUT` | `/objects/{key}` | Update Object Schema By Key / Id |
| `v3` | `PUT` | `/objects/{schemaKey}/records/{id}` | Update Record |

### `opportunities` — 12 operations · Statera: **BUILT (S6)**
*Kanban deal pipelines + 1-click Deal -> Sales Order -> Invoice -> GL*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/opportunities/{id}` | Delete Opportunity |
| `v3` | `DELETE` | `/opportunities/{id}/followers` | Remove Followers |
| `v3` | `GET` | `/opportunities/lost-reason` | Get lost reason |
| `v3` | `GET` | `/opportunities/pipelines` | Get Pipelines |
| `v3` | `GET` | `/opportunities/search` | Search Opportunity |
| `v3` | `GET` | `/opportunities/{id}` | Get Opportunity |
| `v3` | `POST` | `/opportunities/` | Create Opportunity |
| `v3` | `POST` | `/opportunities/search` | Search Opportunities |
| `v3` | `POST` | `/opportunities/upsert` | Upsert Opportunity |
| `v3` | `POST` | `/opportunities/{id}/followers` | Add Followers |
| `v3` | `PUT` | `/opportunities/{id}` | Update Opportunity |
| `v3` | `PUT` | `/opportunities/{id}/status` | Update Opportunity Status |

### `payments` — 23 operations · Statera: **BUILT+S8**
*Orders, Subscriptions, Ledger reconciliation + Stripe/SEPA webhooks*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/payments/coupon` | Delete Coupon |
| `v3` | `DELETE` | `/payments/custom-provider/provider` | Deleting an existing integration |
| `v3` | `GET` | `/payments/coupon` | Fetch Coupon |
| `v3` | `GET` | `/payments/coupon/list` | List Coupons |
| `v3` | `GET` | `/payments/custom-provider/connect` | Fetch given provider config |
| `v3` | `GET` | `/payments/integrations/provider/whitelabel` | List White-label Integration Providers |
| `v3` | `GET` | `/payments/orders` | List Orders |
| `v3` | `GET` | `/payments/orders/{orderId}` | Get Order by ID |
| `v3` | `GET` | `/payments/orders/{orderId}/fulfillments` | List fulfillment |
| `v3` | `GET` | `/payments/orders/{orderId}/notes` | List Order Notes |
| `v3` | `GET` | `/payments/subscriptions` | List Subscriptions |
| `v3` | `GET` | `/payments/subscriptions/{subscriptionId}` | Get Subscription by ID |
| `v3` | `GET` | `/payments/transactions` | List Transactions |
| `v3` | `GET` | `/payments/transactions/{transactionId}` | Get Transaction by ID |
| `v3` | `POST` | `/payments/coupon` | Create Coupon |
| `v3` | `POST` | `/payments/custom-provider/connect` | Create new provider config |
| `v3` | `POST` | `/payments/custom-provider/disconnect` | Disconnect existing provider config |
| `v3` | `POST` | `/payments/custom-provider/provider` | Create new integration |
| `v3` | `POST` | `/payments/integrations/provider/whitelabel` | Create White-label Integration Provider |
| `v3` | `POST` | `/payments/orders/{orderId}/fulfillments` | Create order fulfillment |
| `v3` | `POST` | `/payments/orders/{orderId}/record-payment` | Record Order Payment |
| `v3` | `PUT` | `/payments/coupon` | Update Coupon |
| `v3` | `PUT` | `/payments/custom-provider/capabilities` | Custom-provider marketplace app update capabilities |

### `phone-system` — 4 operations · Statera: **BRIDGE / S7**
*BYO SIP/Twilio/Telnyx adapter (zero markup) + DNI Call Tracking log*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/phone-system/number-pools` | List number pools |
| `v3` | `GET` | `/phone-system/numbers/location/{locationId}` | List active numbers |
| `v3` | `GET` | `/phone-system/numbers/location/{locationId}/available` | List available phone numbers |
| `v3` | `POST` | `/phone-system/numbers/location/{locationId}/purchase` | Purchase number for location |

### `products` — 27 operations · Statera: **BUILT (S1-S5)**
*Surpasses GHL: FIFO valuation layers proved equal to GL Stock 3980*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/products/collections/{collectionId}` | Delete Product Collection |
| `v3` | `DELETE` | `/products/reviews/{reviewId}` | Delete Product Review |
| `v3` | `DELETE` | `/products/{productId}` | Delete Product by ID |
| `v3` | `DELETE` | `/products/{productId}/price/{priceId}` | Delete Price by ID for a Product |
| `v3` | `GET` | `/products/` | List Products |
| `v3` | `GET` | `/products/collections` | Fetch Product Collections |
| `v3` | `GET` | `/products/collections/{collectionId}` | Get Details about individual product collection |
| `v3` | `GET` | `/products/inventory` | List Inventory |
| `v3` | `GET` | `/products/reviews` | Fetch Product Reviews |
| `v3` | `GET` | `/products/reviews/count` | Fetch Review Count as per status |
| `v3` | `GET` | `/products/store/{storeId}/stats` | Fetch Product Store Stats |
| `v3` | `GET` | `/products/{productId}` | Get Product by ID |
| `v3` | `GET` | `/products/{productId}/price` | List Prices for a Product |
| `v3` | `GET` | `/products/{productId}/price/{priceId}` | Get Price by ID for a Product |
| `v3` | `POST` | `/products/` | Create Product |
| `v3` | `POST` | `/products/bulk-update` | Bulk Update Products |
| `v3` | `POST` | `/products/bulk-update/edit` | Bulk Edit Products and Prices |
| `v3` | `POST` | `/products/collections` | Create Product Collection |
| `v3` | `POST` | `/products/inventory` | Update Inventory |
| `v3` | `POST` | `/products/reviews/bulk-update` | Update Product Reviews |
| `v3` | `POST` | `/products/store/{storeId}` | Action to include/exclude the product in store |
| `v3` | `POST` | `/products/store/{storeId}/priority` | Update product display priorities in store |
| `v3` | `POST` | `/products/{productId}/price` | Create Price for a Product |
| `v3` | `PUT` | `/products/collections/{collectionId}` | Update Product Collection |
| `v3` | `PUT` | `/products/reviews/{reviewId}` | Update Product Reviews |
| `v3` | `PUT` | `/products/{productId}` | Update Product by ID |
| `v3` | `PUT` | `/products/{productId}/price/{priceId}` | Update Price by ID for a Product |

### `proposals` — 4 operations · Statera: **DELEGATE+S8**
*DocuSeal sibling + Statera Quote/XRechnung PDF*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/proposals/document` | List documents |
| `v3` | `GET` | `/proposals/templates` | List templates |
| `v3` | `POST` | `/proposals/document/send` | Send document |
| `v3` | `POST` | `/proposals/templates/send` | Send template |

### `saas` — 25 operations · Statera: **OMIT (ANTI-FEATURE)**
*Agency SaaS rebilling markup — antithetical to Omarchy/ONCE self-hosting*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/saas-api/public-api/agency-plans/{companyId}` | Get Agency Plans |
| `v3` | `GET` | `/saas-api/public-api/companies/{companyId}/locations/{locationId}/wallet-balance` | Get Location Wallet Balance |
| `v3` | `GET` | `/saas-api/public-api/get-saas-subscription/{locationId}` | Get Location Subscription Details |
| `v3` | `GET` | `/saas-api/public-api/locations` | Get locations by stripeId with companyId |
| `v3` | `GET` | `/saas-api/public-api/saas-locations/{companyId}` | Get SaaS Locations |
| `v3` | `GET` | `/saas-api/public-api/saas-plan/{planId}` | Get SaaS Plan |
| `v3` | `GET` | `/saas/agency-plans/{companyId}` | Get Agency Plans |
| `v3` | `GET` | `/saas/get-saas-subscription/{locationId}` | Get Location Subscription Details |
| `v3` | `GET` | `/saas/locations` | Get locations by stripeId with companyId |
| `v3` | `GET` | `/saas/saas-locations/{companyId}` | Get SaaS Locations |
| `v3` | `GET` | `/saas/saas-plan/{planId}` | Get SaaS Plan |
| `v3` | `POST` | `/saas-api/public-api/bulk-disable-saas/{companyId}` | Disable SaaS for locations |
| `v3` | `POST` | `/saas-api/public-api/bulk-enable-saas/{companyId}` | Bulk Enable SaaS |
| `v3` | `POST` | `/saas-api/public-api/companies/{companyId}/locations/{locationId}/wallet-balance/complimentary-credits` | Update Location Wallet Balance |
| `v3` | `POST` | `/saas-api/public-api/enable-saas/{locationId}` | Enable SaaS for Sub-Account (Formerly Location) |
| `v3` | `POST` | `/saas-api/public-api/pause/{locationId}` | Pause location |
| `v3` | `POST` | `/saas-api/public-api/update-rebilling/{companyId}` | Update Rebilling |
| `v3` | `POST` | `/saas/allow-attach-rebilling/{locationId}` | Allow Attach Rebilling |
| `v3` | `POST` | `/saas/bulk-disable-saas/{companyId}` | Disable SaaS for locations |
| `v3` | `POST` | `/saas/bulk-enable-saas/{companyId}` | Bulk Enable SaaS |
| `v3` | `POST` | `/saas/enable-saas/{locationId}` | Enable SaaS for Sub-Account (Formerly Location) |
| `v3` | `POST` | `/saas/pause/{locationId}` | Pause location |
| `v3` | `POST` | `/saas/update-rebilling/{companyId}` | Update Rebilling |
| `v3` | `PUT` | `/saas-api/public-api/update-saas-subscription/{locationId}` | Update SaaS subscription |
| `v3` | `PUT` | `/saas/update-saas-subscription/{locationId}` | Update SaaS subscription |

### `snapshots` — 4 operations · Statera: **BUILT (S6)**
*Surpasses GHL: ML-DSA-65 signed versioned snapshots that never delete live data*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/snapshots/` | Get Snapshots |
| `v3` | `GET` | `/snapshots/snapshot-status/{snapshotId}` | Get Snapshot Push between Dates |
| `v3` | `GET` | `/snapshots/snapshot-status/{snapshotId}/location/{locationId}` | Get Last Snapshot Push |
| `v3` | `POST` | `/snapshots/share/link` | Create Snapshot Share Link |

### `social-media-posting` — 20 operations · Statera: **DELEGATE+S7**
*Legacy v2 alias of social-planner (Postiz/Cogsend + S7 comment/DM inbox)*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v2-only` | `GET` | `/social-media-posting/oauth/facebook/start` | Starts OAuth For Facebook Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/google/start` | Starts OAuth For Google Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/instagram/start` | Starts OAuth For Instagram Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/linkedin/start` | Starts OAuth For LinkedIn Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/tiktok-business/start` | Starts OAuth For Tiktok Business Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/tiktok/start` | Starts OAuth For Tiktok Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/twitter/start` | Starts OAuth For Twitter Account |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/facebook/accounts/{accountId}` | Get facebook pages |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/google/locations/{accountId}` | Get google business locations |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/instagram/accounts/{accountId}` | Get Instagram Professional Accounts |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/linkedin/accounts/{accountId}` | Get Linkedin pages and profile |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/tiktok-business/accounts/{accountId}` | Get Tiktok Business profile |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/tiktok/accounts/{accountId}` | Get Tiktok profile |
| `v2-only` | `GET` | `/social-media-posting/oauth/{locationId}/twitter/accounts/{accountId}` | Get Twitter profile |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/facebook/accounts/{accountId}` | Attach facebook pages |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/google/locations/{accountId}` | Set google business locations |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/instagram/accounts/{accountId}` | Attach Instagram Professional Accounts |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/linkedin/accounts/{accountId}` | Attach linkedin pages and profile |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/tiktok/accounts/{accountId}` | Attach Tiktok profile |
| `v2-only` | `POST` | `/social-media-posting/oauth/{locationId}/twitter/accounts/{accountId}` | Attach Twitter profile |

### `social-planner` — 45 operations · Statera: **DELEGATE+S7**
*Postiz (Omarchy App Store) / Cogsend (MIT) for 10-platform posting; S7 ingests comments/DMs*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/social-media-posting/category/queues/{postId}/active-post` | Delete an active post and schedule the next one |
| `v3` | `DELETE` | `/social-media-posting/category/queues/{queueId}/items/{itemId}` | Delete an item from a queue |
| `v3` | `DELETE` | `/social-media-posting/comments/{platform}/{id}/like` | Unlike a comment |
| `v3` | `DELETE` | `/social-media-posting/{locationId}/accounts/{id}` | Delete Account |
| `v3` | `DELETE` | `/social-media-posting/{locationId}/csv/{csvId}/post/{postId}` | Delete CSV Post |
| `v3` | `DELETE` | `/social-media-posting/{locationId}/csv/{id}` | Delete CSV |
| `v3` | `DELETE` | `/social-media-posting/{locationId}/posts/{id}` | Delete Post |
| `v3` | `GET` | `/social-media-posting/category/queues/available-categories` | Get all categories with their queue status |
| `v3` | `GET` | `/social-media-posting/category/queues/{queueId}` | Fetch a category queue by ID |
| `v3` | `GET` | `/social-media-posting/oauth/{locationId}/{platform}/accounts/{accountId}` | Get Available Accounts (Step 2 of 3) |
| `v3` | `GET` | `/social-media-posting/oauth/{platform}/start` | Start OAuth Flow (Step 1 of 3) |
| `v3` | `GET` | `/social-media-posting/{locationId}/accounts` | Get Accounts |
| `v3` | `GET` | `/social-media-posting/{locationId}/categories` | Get categories by location id |
| `v3` | `GET` | `/social-media-posting/{locationId}/categories/{id}` | Get categories by id |
| `v3` | `GET` | `/social-media-posting/{locationId}/csv` | Get Upload Status |
| `v3` | `GET` | `/social-media-posting/{locationId}/csv/{id}` | Get CSV Post |
| `v3` | `GET` | `/social-media-posting/{locationId}/posts/{id}` | Get post |
| `v3` | `GET` | `/social-media-posting/{locationId}/tags` | Get tags by location id |
| `v3` | `PATCH` | `/social-media-posting/{locationId}/csv/{id}` | Start CSV Finalize |
| `v3` | `POST` | `/social-media-posting/category/queues` | Create a new category queue |
| `v3` | `POST` | `/social-media-posting/category/queues/list` | Fetch category queues for a location |
| `v3` | `POST` | `/social-media-posting/category/queues/list/calendar` | Get scheduled posts calendar view |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/create/item` | Create a new item in the queue |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/edit/calendar` | Fetch calendar view for an edit session |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/edit/discard` | Discard edit session changes |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/edit/save` | Save edit session changes |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/edit/start` | Start or resume an edit session |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/items` | Fetch items from a queue |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/items/{itemId}/clone` | Clone a queue item |
| `v3` | `POST` | `/social-media-posting/category/queues/{queueId}/slots` | Fetch slot information for queue items |
| `v3` | `POST` | `/social-media-posting/comments/{platform}` | Create a comment or reply |
| `v3` | `POST` | `/social-media-posting/comments/{platform}/list` | List comments for a post or thread |
| `v3` | `POST` | `/social-media-posting/comments/{platform}/{id}/like` | Like a comment |
| `v3` | `POST` | `/social-media-posting/oauth/{locationId}/{platform}/accounts/{accountId}` | Connect Account (Step 3 of 3) |
| `v3` | `POST` | `/social-media-posting/statistics` | Get Social Media Statistics |
| `v3` | `POST` | `/social-media-posting/{locationId}/csv` | Upload CSV |
| `v3` | `POST` | `/social-media-posting/{locationId}/posts` | Create post |
| `v3` | `POST` | `/social-media-posting/{locationId}/posts/bulk-delete` | Bulk Delete Social Planner Posts |
| `v3` | `POST` | `/social-media-posting/{locationId}/posts/list` | Get posts |
| `v3` | `POST` | `/social-media-posting/{locationId}/set-accounts` | Set Accounts |
| `v3` | `POST` | `/social-media-posting/{locationId}/tags/details` | Get tags by ids |
| `v3` | `PUT` | `/social-media-posting/category/queues/{queueId}` | Update queue settings or status |
| `v3` | `PUT` | `/social-media-posting/category/queues/{queueId}/items/{itemId}` | Update an item in a queue |
| `v3` | `PUT` | `/social-media-posting/category/queues/{queueId}/items/{itemId}/reset` | Reset an item in a queue |
| `v3` | `PUT` | `/social-media-posting/{locationId}/posts/{id}` | Edit post |

### `store` — 18 operations · Statera: **DELEGATE+BRIDGE**
*Orders/FIFO inventory native; headless storefront or Shopify/Woo webhooks*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/store/shipping-carrier/{shippingCarrierId}` | Delete shipping carrier |
| `v3` | `DELETE` | `/store/shipping-zone/{shippingZoneId}` | Delete shipping zone |
| `v3` | `DELETE` | `/store/shipping-zone/{shippingZoneId}/shipping-rate/{shippingRateId}` | Delete shipping rate |
| `v3` | `GET` | `/store/shipping-carrier` | List Shipping Carriers |
| `v3` | `GET` | `/store/shipping-carrier/{shippingCarrierId}` | Get Shipping Carrier |
| `v3` | `GET` | `/store/shipping-zone` | List Shipping Zones |
| `v3` | `GET` | `/store/shipping-zone/{shippingZoneId}` | Get Shipping Zone |
| `v3` | `GET` | `/store/shipping-zone/{shippingZoneId}/shipping-rate` | List Shipping Rates |
| `v3` | `GET` | `/store/shipping-zone/{shippingZoneId}/shipping-rate/{shippingRateId}` | Get Shipping Rate |
| `v3` | `GET` | `/store/store-setting` | Get Store Settings |
| `v3` | `POST` | `/store/shipping-carrier` | Create Shipping Carrier |
| `v3` | `POST` | `/store/shipping-zone` | Create Shipping Zone |
| `v3` | `POST` | `/store/shipping-zone/shipping-rates` | Get available shipping rates |
| `v3` | `POST` | `/store/shipping-zone/{shippingZoneId}/shipping-rate` | Create Shipping Rate |
| `v3` | `POST` | `/store/store-setting` | Create/Update Store Settings |
| `v3` | `PUT` | `/store/shipping-carrier/{shippingCarrierId}` | Update Shipping Carrier |
| `v3` | `PUT` | `/store/shipping-zone/{shippingZoneId}` | Update Shipping Zone |
| `v3` | `PUT` | `/store/shipping-zone/{shippingZoneId}/shipping-rate/{shippingRateId}` | Update Shipping Rate |

### `surveys` — 2 operations · Statera: **SLICE S8**
*Multi-step conditional qualification forms*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/surveys/` | Get Surveys |
| `v3` | `GET` | `/surveys/submissions` | Get Surveys Submissions |

### `users` — 7 operations · Statera: **BUILT (S3-S5)**
*Passkeys + Bearer scoped API tokens + RBAC*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/users/{userId}` | Delete User |
| `v2-only` | `GET` | `/users/` | Get User by Location |
| `v3` | `GET` | `/users/search` | Search Users |
| `v3` | `GET` | `/users/{userId}` | Get User |
| `v3` | `POST` | `/users/` | Create User |
| `v3` | `POST` | `/users/search/filter-by-email` | Filter Users by Email |
| `v3` | `PUT` | `/users/{userId}` | Update User |

### `voice-ai` — 11 operations · Statera: **BRIDGE**
*SIP/LiveKit/Gemini Live adapter calling Statera MCP + booking/CRM*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `DELETE` | `/voice-ai/actions/{actionId}` | Delete Agent Action |
| `v3` | `DELETE` | `/voice-ai/agents/{agentId}` | Delete Agent |
| `v3` | `GET` | `/voice-ai/actions/{actionId}` | Get Agent Action |
| `v3` | `GET` | `/voice-ai/agents` | List Agents |
| `v3` | `GET` | `/voice-ai/agents/{agentId}` | Get Agent |
| `v3` | `GET` | `/voice-ai/dashboard/call-logs` | List Call Logs |
| `v3` | `GET` | `/voice-ai/dashboard/call-logs/{callId}` | Get Call Log |
| `v3` | `PATCH` | `/voice-ai/agents/{agentId}` | Patch Agent |
| `v3` | `POST` | `/voice-ai/actions` | Create Agent Action |
| `v3` | `POST` | `/voice-ai/agents` | Create Agent |
| `v3` | `PUT` | `/voice-ai/actions/{actionId}` | Update Agent Action |

### `workflows` — 1 operations · Statera: **BUILT+S7**
*Surpasses GHL: Lean-proved bounded DAG + cost gates; S7 adds CAPI/Offline Conversion actions*

| Gen | Method | Path | Function Summary |
|---|---|---|---|
| `v3` | `GET` | `/workflows/` | Get Workflow |

