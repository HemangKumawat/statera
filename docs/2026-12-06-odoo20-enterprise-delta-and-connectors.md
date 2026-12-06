# Odoo 20.0 Enterprise delta and the ONCE connector

Verified 2026-12-06 from public pages and the public LGPL tree. The proprietary Enterprise repository was not opened.

Sources:

- Editions matrix, fetched live: https://www.odoo.com/page/editions
- Release notes, September 2026: https://www.odoo.com/odoo-20-release-notes
- Community addon directory names on `odoo/odoo` branch `20.0` (656 directories). License file on that branch: LGPL-3.0. GitHub's detected SPDX for the repo is `NOASSERTION` because the file includes the GPL text under the LGPL header.
- OCA trees on branches `19.0` and `20.0`, GitHub license API, and LICENSE headers read this run.
- 37signals and companion routes/docs cited per row.

This is not legal advice. AGPL and O'Saasy need a lawyer before any combined distribution.

## How to read a row

Statera core stays the six proved primitives in `STATERA-DOCTRINE.md`: one business graph, the living thread, double-entry money and stock, typed extensions, the agent gate, localization packs. A feature is **core** only when it is one of those invariants. A scanner, a mailbox, a wiki, or a bank-feed client is a cartridge.

OCA license on every repo checked: AGPL-3.0. Default branch on those repos is still `19.0`. A `20.0` branch often exists and is only the copier scaffold.

| Place | Meaning |
|---|---|
| core | Invariant already covered by Ledger, Inventory, AgentGate, or ExtensionSafety. The app UI is not copied. |
| OCA | Best open module, with the branch it actually has code on. |
| app | A separate self-hosted product. Connect over HTTP. Do not vendor. |

## Premise corrections

Timesheet is in both editions. The editions page marks only grid view, timer, reminders, and validation as Enterprise. Community `20.0` contains `hr_timesheet`, `hr_timesheet_attendance`, `sale_timesheet`, and `spreadsheet_dashboard_hr_timesheet`.

Field Service is not an app in 20.0. The release notes say it was discontinued and folded into Planning. `industry_fsm` is not in the Community tree. Planning is Enterprise-only.

Omarchy, ONCE, and the companion list are three different things. Omarchy is a Linux desktop (`omacom/omarchy`, MIT, branch `quattro`). ONCE is a Docker app installer. DocuSeal, Paperless, Cal.diy, and the rest are independent projects. There is no `omarchy-server` repository at `basecamp/omarchy-server` or `omacom/omarchy-server`. `omacom/omakub` is archived.

`calcom/cal.com` now resolves to `calcom/cal.diy`. The LICENSE file on `main` is MIT. The README says Cal.diy is for personal, non-production self-hosting, and points production scheduling at hosted Cal.com. That warning is the maintainer's, and it limits using Cal.diy as a restaurant booking engine.

OCA `20.0` branches for helpdesk, contract, payroll, field-service, sign, bank-statement-import, and account-consolidation contained no product modules on this date. Wiring Pons at those branches yields an empty addon.

## Enterprise-only apps

Checkmarks below are the editions matrix: Community cross, Enterprise check. "Absent" means that directory name is not in `odoo/odoo` `addons/` on `20.0`.

### Full Accounting

Editions row, Enterprise only: General Ledger, bank statement reconciliation, analytic accounting, vendor bill OCR, budgets, check writing, consolidation, localizations, reports.

Community already has `account` (Invoicing), `account_payment`, `analytic`, `account_check_printing`, `account_tax_python`, `account_edi_ubl_cii`, `account_peppol`, and many `l10n_*` modules. The editions page still sells analytic accounting, check writing, localizations, and reports inside the Enterprise accounting bundle. The split inside those words was not itemized on the page.

Absent from Community: `account_accountant`, `account_reports`, `account_asset`, `account_budget`, `account_consolidation`, `account_online_synchronization`, `account_followup`, `account_invoice_extract`, `account_batch_payment`, `account_3way_match`.

Release-note deltas under Accounting (the notes do not tag each bullet with an edition):

- Bank feeds name two providers, Syncfy for Latin America and Basiq for Australia. Those are paid third parties.
- Auto-reconcile: matching rules, "Run Auto Reconciliation", bank journals that must come from bank transactions, a reconciliation summary report.
- Assets: depreciation models replace asset models. Rates can be floats. Asset configuration sits on the account.
- Multi-ledger: "Journals are now included instead of excluded in multi-ledger consolidation." An auditable Cumulative Translation Adjustment line was added to the balance sheet, trial balance, and general ledger.
- Bills: line prediction, duplicate detection with red and yellow warnings, purchase-order matching, pay-from-Odoo via PISP, withholding split into amount due / withhold due / net due.
- Follow-ups: manual and automatic invoice reminders.

| Piece | Place | What to use |
|---|---|---|
| Posted double-entry, minor units, locked periods, multi-company wall, CTA as a balancing line | core | `proof/Ledger.lean`. The consolidation worksheet is a report, not a second ledger. |
| Tax, SKR03/SKR04, XRechnung, DATEV | core packs | TOML/CSV localization packs already in the doctrine. Community `l10n_*` is the clean-room source for pack data. |
| Bank file import (CAMT, OFX) | OCA | `OCA/bank-statement-import` AGPL-3.0. Modules `account_statement_import_base`, `_file`, `_camt`, `_ofx` are on `19.0`. The `20.0` tree has no modules. https://github.com/OCA/bank-statement-import |
| Reconciliation matcher | OCA | `account_reconcile_oca` and `account_statement_base` on `19.0`. `20.0` has only `account_statement_base`. https://github.com/OCA/account-reconcile |
| Live bank sync | app, later | Do not reimplement Syncfy or Basiq. A FinTS/PSD2 client is a connector. Not in core. |
| Assets and depreciation schedules | OCA | `account_asset_management` on `OCA/account-financial-tools` `19.0`. Not in that repo's `20.0` tree. The journal entry it posts goes through the ledger. https://github.com/OCA/account-financial-tools |
| Financial reports and budgets | OCA | `mis_builder` and `mis_builder_budget` are on `20.0`. https://github.com/OCA/mis-builder |
| Consolidation worksheet | none verified | `OCA/account-consolidation` exists (AGPL-3.0) and its `19.0` and `20.0` trees had no consolidation module. https://github.com/OCA/account-consolidation |
| Invoice follow-up | OCA | `account_credit_control` on `OCA/credit-control` `19.0`, not on `20.0`. `account_financial_risk` is on both. https://github.com/OCA/credit-control |
| Vendor-bill OCR | app | Paperless-ngx, below. The ledger stores the posted bill, not the pixels. |

### Studio

Enterprise only. `web_studio` and `studio` are absent from Community.

20.0 notes: automation rules can start activity plans, form buttons and tabs can be reordered, Kanban stages edited from the form, list column min/max width, many2many fields in PDF reports, a new report editor, readable technical names, date warnings.

| Piece | Place | What to use |
|---|---|---|
| Custom fields, custom models, no fork | core | `proof/ExtensionSafety.lean` and typed properties. This is the moat. The visual editor is not. |
| View and report painter | none | No OCA module replaces Studio. Community developer mode remains the Odoo path during a Pons transition. Do not port Studio. |

### Sign

Enterprise only. `sign` is absent from Community.

20.0 notes: itsme identity check and itsme Qualified Electronic Signature in 30+ European countries (eIDAS), signer reorder, templates with CC and bulk answer export, fields that write back to the record, touch editing, bookmarks preserved in the signed PDF.

| Piece | Place | What to use |
|---|---|---|
| Signature requests | app | DocuSeal. `sign_oca` exists on `OCA/sign` `19.0` only (repo 39 stars). The `20.0` tree is empty. DocuSeal is the product. It was not verified as an eIDAS QES provider. https://github.com/docusealco/docuseal AGPL-3.0, pushed 2026-11-30. |

DocuSeal HTTP, from https://www.docuseal.com/docs/api on this run:

- Auth header: `X-Auth-Token`
- Hosts: `https://api.docuseal.com`, `https://api.docuseal.eu`, or the on-prem host
- `POST /submissions`, `POST /submissions/pdf`, `POST /submissions/docx`, `POST /submissions/html`
- `GET /submissions`, `GET /submissions/{id}`, `GET /submissions/{id}/documents`
- Templates under `/templates` and `/templates/pdf`
- Webhook event names: `form.viewed`, `form.started`, `form.completed`, `form.declined`, `submission.created`, `submission.completed`, `submission.expired`, `submission.archived`, `template.created`, `template.updated`, `template.archived`
- Also an MCP endpoint at `https://mcp.docuseal.com`. That is their cloud MCP, not something to embed.

### Documents and Spreadsheet

Documents is Enterprise only. `documents` is absent.

Spreadsheet the product row is Enterprise only. Community `20.0` does contain the engine: `spreadsheet` and many `spreadsheet_dashboard_*` modules. `spreadsheet_edition` is absent. The editions page and the tree agree with a split: dashboards can run on the LGPL engine, and the editor product is sold as Enterprise.

20.0 Documents notes: folder groups, fleet auto-sort by license plate, bank-statement attachments, employee payslip folder, markdown preview, multi-file requests, AI rename.

20.0 Spreadsheet notes are a long editor list (pivot styles, named ranges, spill operator, lock sheets, print preview). Edition of each bullet is not stated. Treat the editor list as the Enterprise product the matrix sells.

| Piece | Place | What to use |
|---|---|---|
| File archive, OCR, workflow | app | Paperless-ngx. https://github.com/paperless-ngx/paperless-ngx GPL-3.0, default branch `dev`, pushed 2026-12-06. |
| In-database folders during an Odoo transition | OCA | `dms` is on `OCA/dms` `20.0`. AGPL-3.0. It is not OCR. https://github.com/OCA/dms |
| Dashboard math | core, later | A proved report over the ledger. Do not clone the spreadsheet editor into the kernel. |

Paperless, from `docs/api.md`, `docs/advanced_usage.md`, `docs/usage.md`, and `docs/configuration.md` on `dev`:

- REST UI at `/api/schema/view/`. Document search is `GET /api/documents/`.
- Five auth methods: HTTP Basic, session, `Authorization: Token <token>` (token minted at `POST /api/token/`), remote-user header, and headless OIDC through django-allauth under `api/auth/`.
- OpenID Connect and social login exist since Paperless 2.5.0.
- Workflows can fire an outbound webhook. Allowed schemes default to `http,https` (`PAPERLESS_WEBHOOKS_ALLOWED_SCHEMES`). The webhook JSON body was not copied this run.

### Knowledge

Enterprise only. `knowledge` is absent. 20.0 note is small: right-click an article in the sidebar to edit its settings.

| Piece | Place | What to use |
|---|---|---|
| Published manuals | app | Writebook, below. MIT. |
| Wiki pages inside an Odoo database | OCA | `document_page` and `document_knowledge` are on `OCA/knowledge` `20.0`. AGPL-3.0. https://github.com/OCA/knowledge |

### Planning and Field Service

Planning is Enterprise only. `planning` is absent. Field Service the app is gone. Its 20.0 behavior lives in the Planning notes: auto-plan by customer location, equipment and maintenance-contract flag, ratings, confirmation email, live map, map routing (ordered vs shortest), travel fees, website request form, worksheets moved from Studio fields to property fields, shift priorities, multi-resource shifts, materials on the employee, Mapbox travel times in the Gantt, WhatsApp schedule send.

| Piece | Place | What to use |
|---|---|---|
| Work orders on site | OCA | `fieldservice` and `fieldservice_account` on `OCA/field-service` `19.0`. The `20.0` tree is empty. AGPL-3.0. https://github.com/OCA/field-service |
| Double-booking of a physical asset | core | That constraint is inventory conservation. The map, the route optimizer, and Mapbox are not. |

### Appointments

Enterprise only. `appointment` is absent. `OCA/calendar` `20.0` has no modules.

20.0 notes: accessory products at checkout, reschedule, per-slot capacity, automatic resource assignment by party size, closed days, feedback after the visit, website blocks on the booking page.

| Piece | Place | What to use |
|---|---|---|
| Public booking page | app | Cal.diy, with the maintainer's non-production warning. https://github.com/calcom/cal.diy MIT, pushed 2026-11-13, 50624 stars. README mentions an HTTP API, OAuth, and SAML. Exact routes were not extracted this run. |

### Helpdesk

Enterprise only. `helpdesk` is absent.

20.0 notes: filter tickets whose latest message is the customer's, reminder before auto-close, AI similar-ticket suggestions.

| Piece | Place | What to use |
|---|---|---|
| Ticket mailbox | app | Zammad for a multi-channel helpdesk, FreeScout for a shared inbox. Both AGPL-3.0. HTTP schemas were not opened this run, so they are not ranked on API shape. |
| In-Odoo tickets during transition | OCA | `helpdesk_mgmt` and `helpdesk_mgmt_rating` on `OCA/helpdesk` `19.0`. `20.0` is empty. https://github.com/OCA/helpdesk |
| The timeline on the customer | core | The living thread. The mailbox product stays outside. |

Zammad: https://github.com/zammad/zammad AGPL-3.0, default `develop`, pushed 2026-12-05. README: web helpdesk, email, chat, telephone, social.

FreeScout: https://github.com/freescout-help-desk/freescout AGPL-3.0, default `dist`, pushed 2026-12-06. README: PHP/Laravel shared inbox. The word OAuth appears once; the sentence was not extracted.

### Subscriptions

Enterprise only. `sale_subscription` is absent. 20.0 note: loyalty rules and rewards on subscriptions. A separate note says Sales, Subscription, and Rental prices share one pricelist tab.

| Piece | Place | What to use |
|---|---|---|
| Recurring contracts | OCA | `contract` and `contract_sale` on `OCA/contract` `19.0`. `20.0` is empty. https://github.com/OCA/contract |
| The invoice they generate | core | Posted through the ledger. The schedule is a cartridge. |

### Field Service

See Planning. No separate build.

### Quality

Enterprise only. `quality` and `quality_control` are absent.

20.0 notes: an admin can bypass checks on a transfer, and a failed check has a failure location.

| Piece | Place | What to use |
|---|---|---|
| Quality checks | OCA | `quality_control_oca` on `OCA/manufacture` `19.0`. Not on `20.0`. https://github.com/OCA/manufacture |

### PLM

Enterprise only. `mrp_plm` is absent. Manufacturing itself is in both editions.

20.0 notes: BoM comparison, optional version bump on an ECO, new products introduced by an ECO, one ECO report with cost comparison.

No OCA module named `mrp_plm` was found. BoM data stays with manufacturing. ECO workflow is a later cartridge, not a kernel proof.

### Barcode

The Barcode app row is Enterprise only. Community has `barcodes` and `barcodes_gs1_nomenclature`. The scan-and-validate warehouse app is the Enterprise row.

20.0 notes: backorder choice, barcode lookup to create products, batch receipts, bulk lot creation, inventory count by typed quantity, light-user lock to the Barcode app, package contents pre-encoded by the vendor.

| Piece | Place | What to use |
|---|---|---|
| GS1 identity on a product | core data | A field on the product. Community already models this. |
| Scan client that posts a stock move | client | A thin client of Inventory. Not a new app. |
| OCA scan UI | OCA, stalled | `stock_barcodes` is on `OCA/stock-logistics-barcode` `18.0`, and not on `19.0` or `20.0`. https://github.com/OCA/stock-logistics-barcode |

### Payroll

Enterprise only. `hr_payroll` and `payroll` are absent. `hr_work_entry` is present in Community. `hr_contract` is absent.

20.0 notes: pay-run chatter and a stepped pay-run flow, contract dates frozen once a payslip exists, net-to-gross simulation, salary indexation, rules in multiple categories, test-print a pay run, work entries removed, time off types merged with work entry types, Belgium-specific payroll lines in the localization section (Dimona, joint committees, CP302, meal vouchers).

| Piece | Place | What to use |
|---|---|---|
| Statutory payroll | OCA, not core | `payroll` and `payroll_account` on `OCA/payroll` `19.0`. `20.0` is empty. https://github.com/OCA/payroll |
| German payslips | not this | OCA payroll is not a DATEV Lohnersatz. A DATEV connector is a later cartridge. Yearly statute does not belong in a Lean kernel. |

### Approvals

Enterprise only. `approvals` is absent. The 20.0 release notes have no Approvals heading.

`base_tier_validation` was not in `OCA/server-ux` on branches 17.0, 18.0, 19.0, or 20.0.

| Piece | Place | What to use |
|---|---|---|
| Human co-sign above a ceiling, no self-approval | core | `proof/AgentGate.lean` |
| Multi-category request forms | none verified | Build nothing until a maintained module is actually on a branch. |

### Rental

Enterprise only. `sale_renting` is absent. `sale_rental` was not in `OCA/sale-workflow` on 16.0, 18.0, or 19.0.

20.0 notes: rental products are sales-order lines with a period, one pricelist shared with sales and subscriptions, strikethrough discounts, working schedules replace "unavailability days".

| Piece | Place | What to use |
|---|---|---|
| A unit cannot be promised twice | core | Inventory conservation, extended to a time range. |
| Price for that range | extension | A period on the order line. Not a new application. |

### Marketing Automation

Enterprise only. `marketing_automation` is absent. Email Marketing and SMS Marketing are in both editions. Community has `mass_mailing` and `mass_mailing_sms`.

20.0 release notes were not given a separate feature list beyond the app existing in the matrix. The page's Marketing Automation section header is present in the notes table of contents. This run did not copy a body under it.

| Piece | Place | What to use |
|---|---|---|
| Broadcast mail | already Community, or app | Listmonk when the mailer should be a single binary outside Odoo. https://github.com/knadh/listmonk AGPL-3.0, pushed 2026-12-06. The README does not document the HTTP API. Paths were not invented. |
| Multi-step journeys | app | Mautic. https://github.com/mautic/mautic GPL-3.0 (`LICENSE.txt` on `7.x` says GPL version 3 or later). Pushed 2026-12-06. Heavy. Not core. |

### Social Marketing

Enterprise only. No `social`, `social_facebook`, or `social_push` directory. Community has `social_media` (link fields, not a scheduler).

20.0 notes: mentions, AI post text, Facebook and Instagram stories, per-network schedule time, personal LinkedIn, scheduled first comment.

| Piece | Place | What to use |
|---|---|---|
| Scheduler | app | Mixpost. https://github.com/inovector/mixpost MIT. Last push 2026-03-16. That is nine months idle as of this run. No fresher MIT replacement was verified. |

### Timesheets

Base Timesheet is in both editions. Enterprise only: grid view, timer, reminders, timesheet validation.

20.0 notes, edition not tagged per bullet: ActivityWatch import, a timer in the top menu, assistant rules that can be shared, side-activity rules, duration thresholds.

| Piece | Place | What to use |
|---|---|---|
| Hours on a task | OCA extras | `hr_timesheet_sheet` and `hr_timesheet_begin_end` on `OCA/timesheet` `19.0`. `20.0` has other `hr_timesheet_*` modules, not the sheet. https://github.com/OCA/timesheet |
| Billing those hours | core | The customer invoice posts through the ledger. |
| ActivityWatch | app, optional | The release notes name it. It stays on the device. |

### AI and MCP

Community `20.0` has no `ai` directory. The editions matrix marks one AI row, under Invoicing, as Enterprise only. The release notes do not label the AI section. Together: the AI product is not in the public Community tree, and the only matrix checkmark is Invoicing AI.

Release notes, AI section:

- All AI features require IAP credits.
- Agents update themselves, run from automated and scheduled actions, create records (including from a PDF), update records, filter by period, generate images, reprocess sources, and ask the user before passing a tool-call limit.
- "Topics" were renamed to "skills".
- "Connect to your database via MCP."
- Conversations stored up to 30 days after the last message.
- Buttons for permission requests. Voice input. Default prompts with dynamic values.

| Piece | Place | What to use |
|---|---|---|
| MCP as an interface, simulate-before-commit, company scope, spend ceiling, no mutation of posted records | core | `proof/AgentGate.lean` and `statera mcp`. Already the doctrine. |
| IAP credit meter, vendor model routing, 30-day chat log as a product | not core | Zero-token deterministic core. Models sit at the edge. |
| Per-app AI buttons (rename a file, write a social post, similar tickets, emission factors, financial chat) | not core | Those are calls at the boundary. They do not each become a module. |

## Also Enterprise on the editions page

These were on the same matrix and are easy to miss:

| App | Community tree | Place |
|---|---|---|
| ESG | `esg` absent. 20.0 note: AI assigns emission factors. | Not core. A later report pack. |
| Amazon Connector | absent | Connector, never core. |
| Referrals | absent | Not core. |
| Appraisals | absent | Not core. |
| Phone | `voip` absent. 20.0 notes: call-flow designer, Linphone QR, call logging on the chatter. | App, later. A SIP bridge. The chatter line is the living thread. |
| IoT | row is Enterprise. Community contains `iot_drivers` and `iot_webserial`. | Do not treat the row and the tree as the same thing. Drivers exist in LGPL. The boxed IoT app is what the matrix sells. |
| Shopfloor, control panel, scheduling | child of Manufacturing, Enterprise only. MRP itself is in both. | Shop-floor UI is a client of manufacturing orders. |
| Mobile Android and iOS | Enterprise only on the matrix | A client. The binary already runs on a device. |
| Invoicing → AI | Enterprise only | Covered under AI. |
| Functional support, version upgrades, hosting | services, not apps | Not software to rebuild. |

WhatsApp has a 20.0 release-note section and no editions row. There is no `whatsapp` directory in Community. Edition not stated. Leave it unlabeled.

## ONCE, 37signals, Omarchy

| Project | Repo | SPDX | Auth and API, as read this run |
|---|---|---|---|
| ONCE | https://github.com/basecamp/once | MIT. Pushed 2026-11-26. 2005 stars. | Docker app installer with a TUI and a CLI. Install: `curl https://get.once.com \| sh`. README describes backups, hostname, image swap, email provider, start/stop. No business REST API. |
| Campfire | https://github.com/basecamp/once-campfire | MIT. Pushed 2026-12-06. 4866 stars. Image `ghcr.io/basecamp/once-campfire`. | Human auth is a session, password reset, and a join code. Bot JSON API is nested under rooms: `scope path: "bot"` and `scope path: ":bot_key"` serving messages and boosts. No OAuth route and no webhook resource in the routes that were read. Rust port, also MIT: https://github.com/basecamp/once-campfire-rust |
| Fizzy | https://github.com/basecamp/fizzy | O'Saasy, SPDX `NOASSERTION`. Pushed 2026-12-04. 8330 stars. | LICENSE.md: use, modify, and redistribute, plus a ban on offering the software to third parties as a hosted product whose primary value is Fizzy. OAuth authorization server at `/.well-known/oauth-authorization-server`, token and revocation endpoints. Board-scoped `resources :webhooks` (`board_webhook` route helper). Self-host it. Do not resell it as Statera SaaS. |
| Writebook | https://github.com/basecamp/writebook | MIT. Pushed 2026-12-05. 599 stars. Image `ghcr.io/basecamp/writebook`. | OAuth authorization server, including device authorization (`/.well-known/oauth-authorization-server`, `/oauth/device_authorizations`, `/oauth/tokens`). Books, search, join codes. No webhook route in the routes search. |
| Kamal | https://github.com/basecamp/kamal | MIT. Pushed 2026-12-05. 14794 stars. Docs https://kamal-deploy.org | SSH deploy into Docker, traffic cutover via `basecamp/kamal-proxy`. README has no HTTP API. It ships containers. It is not a peer on the event contract. |
| Omarchy | https://github.com/omacom/omarchy | MIT. Branch `quattro`. Pushed 2026-12-06. 48197 stars. https://omarchy.org | Desktop. No business API. |

Companion licenses were taken from the GitHub license API and, where noted, from the LICENSE file.

| App | Repo | SPDX | Integration surface verified this run |
|---|---|---|---|
| DocuSeal | https://github.com/docusealco/docuseal | AGPL-3.0 | REST + webhooks. See Sign. |
| Paperless-ngx | https://github.com/paperless-ngx/paperless-ngx | GPL-3.0 | Token, Basic, session, remote user, OIDC. Workflow webhooks outbound. |
| Cal.diy | https://github.com/calcom/cal.diy | MIT | README only. Non-production warning. |
| Listmonk | https://github.com/knadh/listmonk | AGPL-3.0 | Single binary. HTTP API not in the README. Not specified here. |
| Vaultwarden | https://github.com/dani-garcia/vaultwarden | AGPL-3.0 | Bitwarden client API, unofficial. README has no business webhook. Secret store only. |
| Plausible | https://github.com/plausible/analytics | AGPL-3.0 | README points at https://plausible.io/docs. Events API not opened. Pageviews are not contacts. |
| Umami | https://github.com/umami-software/umami | MIT | README points at https://umami.is/docs. API not opened. Prefer Umami over Plausible when a permissive license matters. |
| Zammad | https://github.com/zammad/zammad | AGPL-3.0 | README only. |
| FreeScout | https://github.com/freescout-help-desk/freescout | AGPL-3.0 | README only. |
| Mautic | https://github.com/mautic/mautic | GPL-3.0 | Journeys. Not opened beyond the license. |
| Mixpost | https://github.com/inovector/mixpost | MIT | Social scheduler. Push date 2026-03-16. |

Copyleft rule for this stack: AGPL and GPL programs stay separate containers. Statera talks to them over HTTP. Vendoring DocuSeal, Paperless, Listmonk, Zammad, or OCA into the MIT-or-Apache Rust binary is the violation. Pons, as an optional sidecar, is the existing place for AGPL Odoo modules, and even that wants counsel before it is shipped as one network service with the core.

## The connector

One contract. No new message bus, no new identity provider, no shared database.

Name: `statera.thread/1`.

The living thread on the partner, invoice, or order is the only timeline. Each outside app keeps its database and its users.

Inbound, one route on Statera:

`POST /threads/hooks/{source}`

Body:

```json
{
  "spec": "statera.thread/1",
  "id": "01J...",
  "time": "2026-12-06T17:30:00Z",
  "source": "docuseal",
  "type": "submission.completed",
  "actor": { "email": "ada@example.com", "external_id": "sub_42" },
  "thread": { "model": "partner", "id": "optional-statera-id" },
  "url": "https://sign.example/submissions/42",
  "data": {}
}
```

`actor.email` is the join key. It is the only identifier DocuSeal, Paperless, Cal.diy, Zammad, Listmonk, Campfire, and Writebook all have. `thread.id` is set when Statera created the remote object and stored the id. Unknown mail creates nothing automatically. It lands as an unmatched event for a person to attach.

Authenticity: HMAC-SHA256 over the raw body, per-source secret. The secret lives in Vaultwarden. Statera stores a reference, not the secret in the company file. After the HMAC checks, the thread appends its own ML-DSA audit entry. Companions are not asked to speak post-quantum.

Outbound uses the same JSON when Statera calls an app that already has webhooks or a documented REST method. First three calls that are already specified:

1. Sign. Statera `POST /submissions` on the local DocuSeal with `X-Auth-Token`. DocuSeal posts `submission.completed` back. The signed PDF is also stored in Paperless. The thread keeps the URLs.
2. Documents. Paperless `Authorization: Token` against `/api/documents/`. A Paperless workflow webhook posts back to `/threads/hooks/paperless`.
3. Chat. A Campfire bot key posts a message into a room when a thread is @-mentioned. Campfire has no webhook. Polling is the honest option until they add one. Do not wrap Campfire in a private protocol.

Identity, per app, using only what that app already speaks:

| App | How a person gets in |
|---|---|
| Paperless | OIDC via django-allauth, pointed at whatever IdP the host already runs |
| Fizzy, Writebook | They are OAuth servers. Statera is a client. |
| DocuSeal | API token |
| Campfire | Bot key |
| Cal.diy, Listmonk, Zammad, FreeScout, Mautic, Mixpost | Not specified this run. Token in Vaultwarden until their docs are read. |
| Vaultwarden | Not a peer. It holds the tokens. |
| Plausible, Umami | One-way pageview script on a public site. No contact sync. |
| Kamal, ONCE, Omarchy | Install and deploy. They do not emit business events. |

Fizzy stays a linked board for shops that want it, under the O'Saasy ban on reselling Fizzy. Writebook stays the manual. Campfire stays the staff room. None of the three move into the Rust binary.

What this run did not verify: Listmonk, Zammad, FreeScout, Umami, Plausible, and Cal.diy HTTP path lists; the Paperless webhook JSON body; whether DocuSeal on-prem speaks OIDC; any German DATEV payroll interface.
