# Slice S5 clean-room specification: Studio, subscriptions, German payroll boundary, operations apps, AI

**Status:** Proposed. Clean-room. No Odoo Enterprise (OEL-1.0) source was opened. No Sodi or SSTN server was touched.
**Created:** 2026-12-07
**Baseline:** Odoo 19.0 user and developer documentation (mature). Odoo 20.0 release notes, September 2026, plus the 20.0 documentation pages that were live on 2026-12-07.
**Statera anchors already proved:** `proof/ExtensionSafety.lean`, `proof/AgentGate.lean`, `proof/Idempotency.lean`, `proof/Ledger.lean`. Slice S5 in `docs/ARCHITECTURE-MAP.md` is the operations pillar. This file specifies it. It does not implement it.

## What the public record does not support

These are specification inputs, not footnotes.

1. The technical selection keys `draft`, `in_progress`, `paused`, `churned` are not published in the 19.0 subscription manual. The manual publishes UI labels: a confirmed subscription is **In Progress**; the dashboard also lists **Paused**; an administrator close sets a **Churned** banner; the customer portal labels the same subscription **Closed**. Uninvoiced subscriptions are cancelled, not closed. The path into **Paused** is not described on the pages read for this spec. Statera must not copy guessed ORM field names.
2. The exact mid-cycle day-count (inclusive ends, 30/360 versus actual/actual, leap day, timezone of the cut) is not published. The only worked example is **Align to Period Start**: a monthly plan bought on 15 July is invoiced for 15–31 July and charged the full price on 1 August. Upsell proration applies only to **Service** products, not to **Goods**, even when the form text suggests otherwise. A formula copied from a marketplace module is not Odoo’s formula.
3. Germany is absent from the official 19.0 payroll-localization country list (Australia through the United States, including Belgium, the Netherlands, Luxembourg and Switzerland). `l10n_de` is a **fiscal** localization (SKR03/SKR04, DATEV accounting export, UStVA, GoBD). It is not Lohnsteuer, not ELStAM, and not the SV-Meldeverfahren. Marketplace modules that compute a German payslip ship under OPL-1. They are not a clean-room source and they are not copied here.
4. SEPA Direct Debit in Odoo 19.0 is a **mandate plus a pain.008 XML file** uploaded to the bank. It is not in the subscription automatic-payment tokenization list. That list is Adyen, Authorize.net, Flutterwave, Razorpay, Stripe and Xendit. Mollie is a payment provider; the 19.0 matrix snippets do not mark it as tokenizing, and the subscription page does not list it.
5. The official Odoo 20.0 **Subscriptions** release-note section is one line: loyalty rules and rewards on subscriptions. Claims that 20.0 “prorates more fairly” are practitioner commentary, not that section.
6. The 20.0 release notes say work entries and the Planning–Payroll integration were removed, and that work-entry types were merged with time-off types. The 20.0 developer reference, live the same week, still documents `hr.work.entry.type`, worked-day lines, and `categories` pre-filled from those lines. Both sentences are public. They are not the same design. Statera does not resolve the contradiction by reading Enterprise source.
7. A page titled scheduled subscription actions was indexed with a “fourteen days of failed token charges” close rule. Fetching `.../subscriptions/scheduled_actions.html` on 2026-12-07 returned **404**. That number is not a requirement.
8. Direct fetch of the official SEPA batch page returned an empty body in this session. The pain.008 version strings below are from the search index of that same official URL, dated in the index as 2026-02-23. They are marked as such.

## Problem

Businesses pay for five Enterprise surfaces that Community does not ship: a no-code schema and automation toolbox (Studio), a recurring-revenue engine, a payroll calculator aimed at countries Odoo has localized, a cluster of operational apps (Helpdesk, Field Service, Approvals, Rental), and, in 20.0, an agent that can write the database. Statera already has the kernel those surfaces keep reimplementing badly: typed extensions, a company wall, integer money, idempotent posting, and an agent gate that cannot widen itself.

Slice S5 adds the business objects. It does not add a second ledger, a Python `safe_eval` sandbox, or a German statute inside Lean.

## Success metrics

| Gate | Target | How it is measured |
|---|---|---|
| No new `sorry` | `proof/check.sh` still reports zero `sorryAx` after the S5 theorems land | Lean build |
| Subscription replay | The same `(company, contract, period_start)` key inserts one invoice row | Store test, run the generator twice |
| Rental exclusion | Two confirmed reservations of one serial with overlapping half-open ranges cannot both commit | Property test, including a range that only touches at an endpoint |
| Payroll boundary | The German pack contains no Lohnsteuer tariff constants and posts no statutory line that an external run has not acknowledged | Pack lint plus a ledger test |
| Agent ceiling | A subscription change or payslip post above `max_auto_commit_minor` without `human_cosigned` is `DenyNeedsHumanCosign` | Existing `agent_gate` test, extended to the new models |
| Studio replacement | An unsigned TOML pack, a `ledger` namespace, a raw-SQL cap, or a drop of a non-empty column is rejected | Existing `ExtensionSafety` tests |
| SEPA file | A pain.008 document is emitted only when a signed mandate is active and the amount is EUR | Store test |

No latency target is stated. None was measured.

---

## 1. Studio (`web_studio`) and the typed replacement

### What the customer pays for

Studio is the toolbox for changing an app without writing a module. Opening it on a Standard-plan database creates an upsell to Custom: a yearly or multi-year contract gets an upsell order with a 30-day limit; a monthly contract switches at the next bill.

Source: [Studio (19.0)](https://www.odoo.com/documentation/19.0/applications/studio.html), [pricing](https://www.odoo.com/pricing-plan).

The 19.0 manual splits the product into seven chapters:

| Chapter | What a business actually uses it for | Public technical fact |
|---|---|---|
| Fields | A new column on a model, or an existing column dropped onto a view | New technical names are prefixed `x_studio_` by default. The name is editable only while the field is being created. Afterwards it changes under Settings → Technical → Fields. Fifteen ORM field types; Studio offers twenty-one choices because some types are listed twice with a different default widget. |
| Views | Form, list, kanban, calendar, gantt, map, graph, pivot, and the widgets on them | Invisible, required and readonly can be conditional. A label, widget and group visibility can differ per view. |
| Models | A new table, optionally with up to fourteen feature bundles | Contact, assignee, date, date range, pipeline stages, tags, picture, lines, notes, monetary, company, custom sorting, chatter, archiving. |
| Automation rules | Trigger plus one or more actions | The action list includes Update, Update with AI, Sequence, Compute, Create, Duplicate, Activity, Email, SMS, WhatsApp, followers, **Execute Code**, outbound webhook, and Multi Actions. |
| Webhooks | Inbound `POST` that runs an automation | The URL is a secret. **Rotate Secret** invalidates it. Target Record is a Python expression. The documented sales-order example is `model.env[payload.get('_model')].browse(int(payload.get('_id')))`. Creating a row requires **Execute Code**. |
| PDF reports | A QWeb report edited in the UI | 20.0 adds a new editor, Many2many fields in the field selector, a warning when an element is shared with another report, and a translation block that shows the technical context. |
| Approval rules | A gate on a **button**, not a request form | See below. |

Field source: [Fields and widgets (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/fields.html). Studio columns are real columns. Property fields are not: they hang off a parent (a project, a product category) and are not database columns. The 19.0 manual says this in the same chapter, and it is the right split for Statera too.

Model and zip source: [Models, modules, and apps (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/models_modules_apps.html).

Any Studio edit adds a module named `studio_customization`. Export downloads a ZIP from the main dashboard (all customizations, or a chosen set of models). Per model the exporter can flag Demo, Attachments, and Updatable, and can restrict rows with a domain. Import requires the destination to be the **same Odoo version** and to already contain the **same apps**. Studio does not record those apps as dependencies of the ZIP. That is the upgrade foot-gun: the ZIP looks portable and is not.

Automation source: [Automation rules (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/automated_actions.html). Webhook source: [Webhooks (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/automated_actions/webhooks.html).

Triggers fall into five groups: values updated, email events, timing conditions, custom (on create, on create and edit, on deletion, on UI change), and external (inbound webhook). Timing conditions are polled by **Automation Rules: check and execute**, default every 4 hours. A delay shorter than about 40 hours raises that frequency automatically (the manual’s example is every 18 minutes). An action runs only when its timestamp sits strictly between the previous run and the current run. The manual tells the administrator to run the cron once by hand at creation so historical rows are not replayed. That is an operational idempotency hint, not a key.

**Execute Code** is Python with `env`, `model`, `record`, `records`, `time`, `datetime`, `dateutil`, `timezone`, `float_compare`, `log`, `UserError`, `Command`, and an optional returned `action`. Maintenance of that code is **not** included in the Standard or Custom plan. The manual points at extra fees. On UI change, Execute Code is the only allowed action, and it does not run if another automation wrote the field.

Outbound **Send Webhook Notification** is a `POST` of selected fields. The sample payload is a preview, not a signed contract.

20.0 Studio, from the release notes only: automation rules can start activity plans; form buttons, smart buttons and tabs can be reordered; kanban stages can be edited from the form; list columns get a minimum and maximum width; Many2many fields can enter PDF reports; the report editor is new; technical names of Studio fields are “more readable”; a date or datetime field can warn on a past or future date. Source: [Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes) (September 2026), Studio section.

### Approval rules on a button

Source: [Approval rules (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/approval_rules.html).

A rule is attached to one button in one view. Each step names Approvers (users) and/or an Approver Group, optionally a filter, a description, and users to notify by internal note. Several steps have an integer **Approval Order**. **Exclusive Approval** stops one user approving two steps of the same record. A later-step user may approve or reject an earlier step unless Exclusive Approval is on.

An unauthorized click shows an error and creates an activity for the approvers. An authorized user either presses the button (last step) or approves via the avatar icon. Rejection, revoke, and delegation exist. Delegation is for **all records**, until a date (empty means forever), and is not per document. Every such action writes the chatter and a **Studio Approval Entry** (developer mode, Settings → Technical → Studio Approval Entries).

This is not the Approvals application. That application is a request inbox. Studio approval is a lock on a button.

### How Statera replaces it

Studio’s moat is the custom field and the custom model. The painter, the ZIP, and the Python action are the liability. `ExtensionSafety.lean` already rejects an unsigned manifest, a protected namespace (`core`, `ledger`, `stock`, `auth`, `pqc`), a forbidden capability (`rawSqlBypass`, `rawFilesystem`, `disablePqc`), and a drop of a non-empty column. Admitted extensions only append fields. Those six theorems stay the gate. S5 does not weaken them to make a view editor possible.

The unit of extension is a signed TOML pack, not an XML view inherit and not a row in `ir.model.fields`.

```toml
spec = "statera.extension/1"
name = "hospitality.guest_note"
namespace = "hospitality"          # rejected if core|ledger|stock|auth|pqc
signed_by = "ml-dsa-65:…"

[[field]]
model = "partner"
name = "guest_note"               # stored as hospitality.guest_note, never x_studio_*
ty = "text"
required = false

[[automation]]
name = "flag overdue rental"
trigger = { kind = "schedule", cron = "0 * * * *" }
when = "rental.reservation.state == 'confirmed' && rental.reservation.end < now"
action = { kind = "draft", model = "thread.note", template = "overdue" }
# kind = "python" does not exist
```

Rules the loader enforces before the pack is admitted:

- Namespace and field names match `[a-z][a-z0-9_]{0,40}`. No prefix is invented at click-time and renamed later.
- A field type is one of `text`, `bool`, `int`, `minor`, `date`, `datetime`, `ref`, `refs`. Money is `minor` (integer minor units) plus a currency already on the row. There is no float money column.
- `ref` names a model. It does not create a reverse One2many by itself. The reverse is a query.
- An automation action is `draft`, `emit_webhook`, or `render`. It is not `post`, not `delete`, and not raw Python. Posting goes through the ledger and through `AgentGate` when an agent caused it.
- An inbound webhook is an extension cap `emitWebhook` in reverse: the route is `POST /threads/hooks/{source}` already specified as `statera.thread/1` in `docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md`. The body is HMAC-SHA256. The handler enqueues a draft. It does not `browse()` an id out of the JSON and write a currency.
- A button gate is data, not a view patch. See section 4.
- PDF layout is a versioned template id plus a field list. Shared blocks are named includes. There is no silent copy of a QWeb arch into a ZIP that forgets its module dependencies.
- Migrations are a second manifest: `add_field` is free; `drop_field` is rejected while any row has a non-empty value (`destructive_column_drop_rejected`). A transform is an explicit, reviewed function, shipped as its own signed pack, not a checkbox named Updatable.

WASM enters only as a sandboxed plugin with the caps `readModel`, `draftModel`, `emitWebhook`, `renderView`. The WIT world has no filesystem and no SQL handle. That is `unsafe_plugin_never_admitted` applied to a real loader, not a new theorem family.

```mermaid
flowchart LR
  pack["Signed TOML pack"] --> gate["checkExtension"]
  gate -->|reject| stop["Schema unchanged"]
  gate -->|admit| schema["Append fields only"]
  wasm["WASM guest"] --> caps["Cap check"]
  caps --> draft["Draft row or webhook"]
  draft --> ledger["Ledger.lean post"]
  ledger --> chain["ML-DSA-65 audit link"]
```

The visual editor is a client of this pack. It is not the source of truth. Export is `statera extension export`, which writes the TOML that was admitted, not a reconstruction of clicked XML.

---

## 2. Subscriptions and recurring billing

### Objects the 19.0 manual actually defines

Sources: [Subscriptions (19.0)](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions.html), [Close](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/closing.html), [Upsell](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/upselling.html), [Renewals](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/renewals.html), [Automatic payments](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/automatic_payments.html), [Reports (19.0, German edition of the same chapter)](https://www.odoo.com/documentation/19.0/de/applications/sales/subscriptions/reports.html).

A subscription is a **sales order** with a recurring plan. Confirming the quotation creates the subscription and sets the status to **In Progress**. Products sold on the eCommerce site confirm themselves.

A **recurring plan** has:

- **Billing Period** in weeks, months, or years. The **Days** unit is rejected for subscriptions. The manual says the daily unit is reserved for rentals, so that a sales order cannot generate an invoice every day.
- **Automatic Closing**, a number of days. The worked example: renewal on the 1st, closing value 15, the subscription closes on the 16th if unpaid.
- **Align to Period Start**. New and renewed plans bill on the first day of the next period. A purchase mid-period is invoiced at a reduced amount. A custom anchor (the 5th of each month) is documented as **not available** without custom development.
- Optional company, so the plan is local to one company in a multi-company database.
- An invoice email template. The default is `Invoice: Sending`.
- Self-service flags: **Closable** (and, when on, close on a chosen date or at the end of the current period), **Add Products** (a portal quantity change creates an upsell quotation), **Renew**, and **Optional Plans** (switching plans creates a new quotation or a renewal).
- A pricing tab of product, variant, pricelist and recurring price. Those prices win over the product form.

The product itself keeps Subscriptions and Sales enabled. Invoicing policy matters: a physical product on the wrong policy errors at invoice time, and physical products must use ordered quantities. Recurring prices on the product can differ by plan. Longer plans are the intended discount.

### Lifecycle that is safe to implement

```mermaid
stateDiagram-v2
  [*] --> quotation
  quotation --> in_progress: confirm
  quotation --> cancelled: cancel before invoice
  in_progress --> in_progress: invoice period
  in_progress --> upsell_quote: upsell or portal quantity change
  upsell_quote --> in_progress: confirm upsell
  in_progress --> renewal_quote: renew
  renewal_quote --> in_progress: confirm renewal
  in_progress --> payment_failure: token charge fails
  payment_failure --> in_progress: human clears the exception
  in_progress --> churned: close after invoice
  in_progress --> paused: documented as a dashboard status, transition not published
  paused --> in_progress: transition not published
```

Constraints taken from the manual, not from a state diagram Odoo did not publish:

- Upsell requires the subscription to have been invoiced already. Confirming the upsell quotation adds the lines to the original subscription. Prices on that quotation are prorated to the time left in the current invoicing period, **for services only**.
- Renewal requires a confirmed subscription, a recurring plan, and the initial invoice paid. Confirming the renewal creates a sales order and a Sales History smart button.
- Close requires an invoice. The administrator sets a date and a reason. The customer, if Closable is on, picks a preconfigured reason and cannot type one. The portal then says Closed. The database banner says Churned.
- A failed automatic payment sets a **Payment Failure** tag and ticks **Contract in exception**. Scheduled actions stop. The manual’s reason is explicit: the charge may have succeeded at the provider while Odoo did not record it, and a later cron must not charge again. A human checks the chatter. If the money did not move, they clear the flag in developer mode. If it did, they post the invoice by hand, which moves the next invoice date, then clear the flag. While the tag remains, Odoo ignores the subscription until the order is closed.

That exception flag is the public idempotency story. It is a lock held by a person, not a unique key inside the cron.

### Proration Statera will actually prove

Odoo’s published behaviour is the Align-to-Period-Start example and the service-only upsell rule. Statera defines its own rule and proves that rule. It does not claim the rule is Odoo’s.

For a period `[start, end)` and a change at instant `t` with `start ≤ t < end`:

- `period_days` and `remaining_days` are civil dates in the company’s timezone, end-exclusive.
- `prorated_minor = floor(full_minor * remaining_days / period_days)`.
- The rounding remainder stays with the house on the next full invoice, never as a second prorated line.
- A goods line is never prorated. A service line is.
- A credit for a downgrade is a draft credit note for the unused service portion, same formula, and it does not reduce the recurring price until the next period starts.
- `prorated_minor ≤ full_minor`. Summing the prorated stub and the following full periods over a closed contract equals the sum of the contracted prices for those periods, plus at most one minor unit of remainder per stub.

The Days billing unit stays illegal on a subscription plan. Rentals use it.

### Collection

Three rails, because the public product mixes them and they are not the same.

**1. Tokenized card autopay.** The 19.0 subscription page names six providers that tokenize: Adyen, Authorize.net, Flutterwave, Razorpay, Stripe, Xendit. Odoo stores a token, not the card. It says so: Odoo is not PCI DSS certified and outsources tokenization. Source: [Automatic payments](https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/automatic_payments.html) and the provider chapter linked from [Online payments (19.0, German)](https://www.odoo.com/documentation/19.0/de/applications/finance/payment_providers.html).

Statera calls the provider with an idempotency key equal to the invoice id. Stripe’s public contract for that is the `Idempotency-Key` header, documented at [Stripe idempotent requests](https://docs.stripe.com/api/idempotent_requests). A timeout leaves the invoice in `collection_unknown`. The scheduler will not create a second charge. That is the Contract-in-exception rule, made into a key so a person is not the only lock.

**2. SEPA Direct Debit (pain.008).** Indexed official page: [SEPA Direct Debit customer payments (19.0)](https://www.odoo.com/documentation/19.0/applications/finance/accounting/payments/batch_sdd.html). The index excerpt says: enable SDD, set a creditor identifier (the documented test id is `DE98ZZZ09999999999`), generate an XML of payments to collect under mandates, and upload it to the bank. Default format **pain.008.001.02**. If the bank asks for the 2023 version, the bank journal’s incoming-payments tab can select **pain.008.001.08**. The same chapter family distinguishes vendor credit transfer: default pain.001.001.03, and for Germany **pain.001.003.03**. Source for the vendor side, fetched in full: [Pay by SEPA (19.0, German)](https://www.odoo.com/documentation/19.0/de/applications/finance/accounting/payments/pay_sepa.html). SDD is for EUR only.

Statera emits pain.008 only from a mandate row that has a signed date, an IBAN, a creditor id, a sequence type (`FRST`, `RCUR`, `OOFF`, `FNAL` as in the EPC core scheme), and an amount in EUR minor units. The message id is unique per file. A file is a document. It is not a posted payment. The payment posts when the CAMT statement says the money arrived, through the existing ledger. A reject (`pain.002` or a CAMT return) sets `collection_unknown` and does not generate a second file for the same invoice until a human clears it.

The EPC guideline URL linked from older write-ups returned 404 on 2026-12-07. The scheme names above are the public EPC core sequence types as used by every pain.008 implementation; the file Statera writes is validated against the ISO 20022 message the bank asked for, not against a dead EPC HTML page.

**3. Mollie.** Not specified as a subscription token provider by Odoo 19.0. A later connector may call Mollie. It does not enter the kernel, and it does not share the SEPA file generator.

### MRR, ARR, NRR, churn

The 19.0 report chapter, confirmed on the German edition of the same book, exposes:

- Subscriptions analysis, with measures **Monthly Recurring**, **Quantity**, **Recurring Revenue**, **Untaxed Total**, **Yearly Recurring**, **Count**. Default filter family includes **In Progress or Paused** and **Recurring**.
- Retention analysis, a table of retention percentages over a chosen period.
- MRR breakdown, with measures **Active subscription change**, **ARR change**, **MRR change**.
- MRR analysis over time.

Older public manuals (15.0 and 16.1) define the words in prose: MRR is recurring subscription revenue normalised to a month; ARR is that figure times twelve and is not a forecast; NRR in those pages means **non-recurring** revenue, not net revenue retention. The 19.0 chapter that was opened does not restate a net-revenue-retention formula. Statera uses the names as follows, and labels them as its own definitions:

| Name | Definition Statera will store | Not this |
|---|---|---|
| MRR | Sum of `recurring_minor` of contracts in `in_progress` or `paused`, normalised to a month: weekly `× 52/12`, yearly `/ 12`, monthly unchanged. Integer division, remainder recorded. Tax excluded. | A sum of invoices |
| ARR | `MRR × 12` | A bookings forecast |
| Non-recurring | Invoice lines marked one-off, including prorated stubs | “NRR” as net revenue retention |
| Net revenue retention | `(start_mrr + expansion - contraction - churn) / start_mrr` for a cohort, in basis points | The 19.0 measure list |
| Logo churn | Contracts that entered `churned` in the period, over contracts in `in_progress` at the start | A payment failure that is still open |
| Cohort | The month the contract first entered `in_progress` | The month of the last invoice |

Expansion, contraction and churn are movements of `recurring_minor`, written when a line price changes or a contract enters `churned`. They are not recomputed from invoice history, because a prorated stub would otherwise look like a price change.

### Idempotency guarantees Statera owes

| Event | Key | Second delivery |
|---|---|---|
| Generate the invoice for a period | `(company_id, contract_id, period_start)` unique | Return the existing invoice id |
| Charge a token | `(invoice_id)` as the provider idempotency key | No second charge; state becomes `collection_unknown` on timeout |
| Emit pain.008 | `(message_id)` unique; each instruction id unique | Rebuild the file bytes, do not invent a new message id |
| Confirm upsell | `(contract_id, upsell_quote_id)` | Lines are added once |
| Close | `(contract_id)` where state is already `churned` | Same reason, same end date, no second movement |
| Portal self-service | Same keys, actor = customer | Same as an administrator |

`proof/Idempotency.lean` already covers the ledger key. S5 extends the statement to the contract period key. A webhook replay of `invoice.paid` must hit the same key.

20.0 delta, official and only this: loyalty rules and rewards can be created for subscriptions. Source: [release notes](https://www.odoo.com/odoo-20-release-notes), Subscriptions section. Loyalty is a price modifier on the recurring line. It is not a second proration engine. The same release notes, under Sales, also mention loyalty-point expiration. That is a sales feature. It is not restated under Subscriptions.

Community substitute, read this session from the 19.0 branch README: [OCA/contract](https://github.com/OCA/contract) `19.0`, AGPL-3.0, including `contract` 19.0.1.7.1, `subscription_oca` 19.0.1.1.5, `contract_variable_qty_prorated`, `contract_payment_mode`. The invoice those modules generate still posts through Statera’s ledger if they run in a Pons sidecar. They are not vendored into the Rust binary. The `20.0` tree was empty in the 2026-12-06 pass recorded in `docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md`. It was not re-cloned for this file.

---

## 3. German HR and payroll: the legal boundary

### What Odoo 19 and 20 actually compute

The 19.0 payroll introduction says a contract carries a salary structure, a working schedule and benefits, and that the country localization **must** be installed because it holds the taxes. Source: [Payroll (19.0, German)](https://www.odoo.com/documentation/19.0/de/applications/hr/payroll.html). The country list is the boundary: [Payroll localizations (19.0)](https://www.odoo.com/documentation/19.0/applications/hr/payroll/payroll_localizations.html). Germany is not on it. Belgium is, and the 20.0 release notes then spend many lines on Dimona, joint committees, CP302 and meal vouchers. Germany gets accounting lines in the localization chapter and no payroll package in that list.

The engine, as the **20.0 developer reference** describes it (public documentation, not a dump of Enterprise Python):

Source: [Salary structures and rules (20.0)](https://www.odoo.com/documentation/20.0/developer/reference/standard_modules/payroll/hr_salary_rule.html), [Payslips (20.0)](https://www.odoo.com/documentation/20.0/developer/reference/standard_modules/payroll/hr_payslip.html).

- An employee **version** (`hr.version`) points at a structure type and a structure. The version holds the wage and the schedule. 20.0 folded what 19.0 called the contract into this version. The release notes say contract dates freeze once a payslip exists.
- A **structure** (`hr.payroll.structure`) is an ordered list of **rules** (`hr.salary.rule`). A rule’s `code` is a Python identifier and is unique inside each structure it belongs to. Rules are many2many across structures.
- A **category** (`BASIC`, `ALW`, `GROSS`, `DED`, `NET`, `COMP`, `EXTRA_HOURS`, plus localization children) accumulates totals. A parent category is not cosmetic: a rule in a child also increases the parent.
- Worked-day lines pre-fill `categories` from the work-entry type **before any rule runs**. The usual basic rule is `result = categories['BASIC']` and has **no category of its own**, because assigning `BASIC` again would double the wage. Deductions are negative so net is a sum. Employer `COMP` is outside net.
- For each rule the engine sets `result = None`, `result_qty = 1.0`, `result_rate = 100`, then evaluates a condition and an amount with `safe_eval`. The line total is `amount * quantity * rate / 100`. Localizations override the rounding.
- Conditions: `none`, `python` (`result` truthy), `domain` on the payslip, `property_input`. Amounts: `fix`, `percentage`, `code`, `property_input`.
- Order is `round_of_computation`, then `sequence`. Higher rounds exist so a rule can see other payslips in the same pay run. That is the batch coupling.
- Inputs arrive as `hr.payslip.input`: from employee properties (`input_usage_employee`), from the payslip or a salary attachment (`input_usage_payslip`). Several inputs with one code are summed, and the rule runs **once per input line**.
- A user edit of a critical field (code, categories, structures, sequence, condition, amount) flags `modified_by_user` and sets the XML id `noupdate`. `action_reset_rule()` reloads the country data files. System rules can be archived, not deleted.
- Accounting: `partner_id` is the third party, and `hr_payroll_account` adds the accounts. The line can count toward employer cost. The journal entry is the localization’s chart, posted with the pay run. Statera does not invent the account mapping from this paragraph; the public page says the accounts are added by that module and does not list German accounts, because there is no German payroll localization.

20.0 product notes, [release notes](https://www.odoo.com/odoo-20-release-notes), Payroll section, fetched by section:

- Chatter on pay runs.
- Contract dates cannot be modified once a payslip exists (the note’s heading is “Contract date modification”; the body of the neighbouring net-to-gross and pay-run items was read).
- Net-to-gross simulation: start from a target net and see the cost. This is a calculator on top of whatever localization is installed. It does not create a German localization.
- A stepped pay-run flow, a one-click test print of payslips before validation, salary indexation by percentage and/or a fixed amount.
- Expense products can be tied to a salary rule.
- Working schedules can be “hours per day” without a start and end clock time.
- **Work entries and the Planning–Payroll integration have been removed. Work entry types and time off types have been merged.**

Hold that last bullet next to the developer page, which still tells a localization author to pre-fill `BASIC` from worked days of type `002.00`. Until Odoo publishes a corrected developer page, a clean-room port treats **time off and attendance as the inputs**, and treats “work entry” as an internal name that may still exist in the engine. It does not build a Planning-to-payroll bridge that 20.0 says it deleted.

Salary adjustments in 19.0 (attachment of salary, assignment of salary, child support) are other inputs with a code, linked to a rule. Source: [Salary adjustments (19.0, German)](https://www.odoo.com/documentation/19.0/de/applications/hr/payroll/salary_attachments.html). They are generic. They are not a German Pfändung implementation. A German wage garnishment has its own statutory table. It belongs in the payroll office’s system.

Attendance, time off and planning, as inputs rather than as a payroll engine:

- Time off types carry an approval mode, including “no validation”. Source: [Time off (19.0)](https://www.odoo.com/documentation/19.0/id/applications/hr/time_off.html).
- Helpdesk assignment already consults time off: an employee on leave is skipped. That is the right shape of the data. The payroll office consumes the same leave, it does not get a second copy typed into DATEV by hand if Statera can export it.
- Planning in 20.0 is where Field Service went. It is a roster. It is not a payslip.

### The German boundary, in public law

Lohnsteuer is computed by the employer from the employee’s ELStAM and the BMF Programmablaufplan. The PAP for 2026 was published 12 November 2025 under § 39b (6) and § 51 (4) no. 1a EStG. It covers wage tax, Solidaritätszuschlag and the Kirchenlohnsteuer base for periods ending after 31 December 2025 and before 1 January 2027. The BMF letter records a Grundfreibetrag of 12 348 euro, a Kinderfreibetrag of 4 878 / 9 756 euro, and a Solidaritätszuschlag Freigrenze of 20 350 euro for that plan. A further BMF letter dated 4 December 2026 already sets transitional rules for the January 2027 deduction. Sources:

- [Programmablaufpläne 2026, BMF data portal](https://www.bundesfinanzministerium.de/Datenportal/Daten/frei-nutzbare-produkte/Anwendungen/Programmablaufplan-2026/Programmablaufplan-2026.html)
- [BMF topic page](https://www.bundesfinanzministerium.de/Web/DE/Themen/Steuern/Steuerarten/Lohnsteuer/Programmablaufplan/programmablaufplan.html)
- [Anlage 1 PDF, stand 12 November 2025](https://www.bundesfinanzministerium.de/Datenportal/Daten/frei-nutzbare-produkte/Anwendungen/Programmablaufplan-2026/Programmablaufplan-2026-Anlage1.pdf?__blob=publicationFile&v=3)

ELStAM replaced the paper Lohnsteuerkarte on 1 January 2013. The BZSt forms the features (Steuerklasse, Faktor, Kinderfreibeträge, Freibetrag, Kirchensteuerabzugsmerkmal, and the KV/PV values under § 39 (4a) EStG) and serves them to the employer through ELSTER. The employer applies them. The BZSt does not let the employer edit them. A block under § 39e (6) sentence 6 stops the retrieval. The KV/PV feed uses the ELMA mass interface and an XSD (the public handbook’s current note says schema 1.1, valid from 24 March 2025; the March 2026 handbook part 3 also mentions schema 2.0 — both statements are on bzst.de, so a connector pins the schema version it was certified against). Sources:

- [Das Verfahren ELStAM](https://www.bzst.de/DE/Unternehmen/ELStAM/ELStAM_Das_Verfahren/ELStAM_Das_Verfahren_node.html)
- [Downloads, including the Kommunikationshandbuch](https://www.bzst.de/DE/Unternehmen/ELStAM/Downloads/Downloads_node.html?lv2=90790)
- [KV/PV for employers](https://www.bzst.de/DE/Unternehmen/ELStAM/KV_PV_Arbeitgeber/kv_pv_arbeitgeber.html)

Social-insurance filings (DEÜV registration, contribution statements, AAG) go to the statutory health-insurance data offices, not to the tax office. The communication stack is the one employers know as the SV-Meldeverfahren. This spec did not open the current ITSG handbook, so no record layout is reproduced. Reimplementing that stack inside an ERP kernel is how payroll projects fail an audit.

The audit export that does sit next to Statera’s existing GoBD work is the **Digitale LohnSchnittstelle**. BZSt published DLS package 2026.1 with a stated date of 31 October 2025. It is an export for a Lohnsteuer-Außenprüfung. It is not a calculation. A future pack can emit it from the **imported** payroll result. It is not a reason to compute the tax.

### What Statera owns, and what it bridges

| Own in the Rust core | Bridge, never reimplement |
|---|---|
| Employee, company, contract dates, working schedule, time-off balances, attendance punches | ELStAM retrieval and the monthly list |
| Expense lines that are allowed to become a payroll input | Lohnsteuer, Soli, Kirchensteuer via the PAP |
| A movement file: personnel number, wage type, hours, bonus, deduction, unpaid leave days | SV contributions, U1, U2, insolvency levy, Beitragsnachweis |
| The acknowledged net and the employer cost, as a balanced journal | DEÜV / AAG filings |
| A payslip PDF that is a **render of the external result**, marked as such | Lohnsteuer-Anmeldung to ELSTER |
| The period lock so a closed month cannot be edited | The yearly PAP refresh |

The bridge targets, in the order a German company actually uses them:

1. **DATEV Lohn und Gehalt** or **DATEV LODAS**, operated by the Steuerberater. The public marketplace description of this handoff (not DATEV’s own interface contract, which was not opened) is a monthly file of variable movements keyed by Beraternummer, Mandantennummer, Personalnummer and Lohnart. Statera’s file is a documented CSV with those four keys plus amount in minor units, hours as integer minutes, and a movement id. The Steuerberater’s importer is their problem. Statera does not claim the file is a certified DATEV format until a public DATEV record layout is pinned in a later cartridge.
2. **Lexware lohn+gehalt**, for the company that does not have a DATEV office. Same CSV. A different cartridge. Not a second payroll engine.
3. Never a PAP interpreter in `statera-core`. A year-scoped WASM cartridge could run the BMF plan later, under `ExtensionSafety`, with the year’s XML as data and the output as a draft the human posts. That cartridge is out of S5. Putting § 32a EStG brackets in Lean would freeze a number that the BMF replaced again on 4 December 2026 for the following January.

Net-to-gross, which 20.0 advertises, is a simulation. In Statera it is `simulate_only` on `AgentGate`: it returns a draft breakdown and writes nothing. For a German employee the draft says “statutory lines unknown until the payroll office returns them”, unless a certified cartridge is loaded. It does not invent a net.

The journal entry, when the office’s result comes back:

```text
Dr  6000 wage expense          gross + employer SV     (from the return file)
Dr  6020 employer contributions employer SV
    Cr  1740 wage tax payable   Lohnsteuer+Soli+KiSt
    Cr  1741 SV payable         employee + employer SV
    Cr  1600 bank or 1750 net   net pay
```

Account numbers are SKR03 examples for the story, not a localization pack. The pack already owns SKR03/SKR04. The proof obligation is the one `Ledger.lean` already has: the move balances, the period is open, the company matches, and the idempotency key `(company, payroll_run, employee)` posts once. Statutory amounts are inputs. They are not recomputed at post time. A mismatch between the file’s net and the sum of lines is a reject, not a rounding plug.

```mermaid
sequenceDiagram
  participant S as Statera
  participant O as Payroll office
  participant L as Ledger
  S->>O: movements.csv (hours, bonuses, leave)
  O->>O: PAP, ELStAM, SV
  O->>S: result.csv (net, tax, SV, employer cost)
  S->>S: simulate, human co-sign above ceiling
  S->>L: one balanced move per employee
```

OCA’s payroll engine on the 19.0 branch is the community calculator ([OCA/payroll](https://github.com/OCA/payroll)). The 2026-12-06 pass found `payroll` and `payroll_account` there and an empty `20.0` tree. It is a rule engine of the same family as Odoo’s, without a German statute. It is not the bridge.

---

## 4. Helpdesk, Field Service, Approvals, Rental

### Helpdesk and the SLA clock

Sources: [Helpdesk (19.0)](https://www.odoo.com/documentation/19.0/id/applications/services/helpdesk.html), [SLA (19.0)](https://www.odoo.com/documentation/19.0/applications/services/helpdesk/overview/sla.html), [Track and bill time (19.0)](https://www.odoo.com/documentation/19.0/id/applications/services/helpdesk/advanced/track_and_bill.html), [SLA status analysis is linked from the reports chapter](https://www.odoo.com/documentation/19.0/applications/services/helpdesk/overview/reports.html).

A team has a pipeline of stages. New tickets can be assigned automatically. An employee with time off booked is skipped; if nobody is available the assigner looks forward on the calendar. SLA policies are on by default for a new team. A policy has one team (required), a priority (empty means low priority, zero stars), tags, customers, and, when timesheets are on, services tied to a sales-order line. The target is a **Reach Stage** plus a duration in working hours. **Excluding Stages** do not count. The clock starts at ticket creation. Working hours default from the company schedule. The earliest deadline of several matching policies is shown; when it passes, the next one is shown. A miss turns the tag red and the red tag stays after the ticket later reaches the stage. Reports: tickets analysis, SLA status analysis (including hours to first response, which excludes the automatic stage email), customer ratings. The SLA report has pivot, graph and cohort views.

Time billing: the team enables Timesheets and Time Billing and names a project. The product **Service on Timesheets** invoices **Based on Timesheets**. Prepaid support is a second product with invoicing policy **Prepaid/Fixed Price**. The chain is ticket → timesheet line on the project → invoice line. The invoice posts through accounting. Statera posts it through `Ledger.lean` and nowhere else.

20.0 Helpdesk, release notes: a filter for tickets whose latest message is the customer’s, and a reminder before auto-close. That is the whole section that was read.

OCA: [OCA/helpdesk](https://github.com/OCA/helpdesk) `helpdesk_mgmt` on 19.0, empty on 20.0 as of the 2026-12-06 pass. The mailbox product, if one is wanted, stays Zammad or FreeScout in its own container, as the connector note already says. The SLA clock is small enough to own.

### Field Service, now a Planning shift

19.0 worksheets are designed in Studio. Turning worksheets on installs Studio and can change the pricing plan. Source, Traditional Chinese edition of the 19.0 page, content in English in the warning: [Worksheets (19.0)](https://www.odoo.com/documentation/19.0/zh_TW/applications/services/field_service/worksheets.html). A saved worksheet flips the smart button to “complete” even with empty optional fields. Required fields block the save.

20.0 deletes the Field Service app. The release notes say its features now live in Planning. The 20.0 manual agrees: [Field service (20.0)](https://www.odoo.com/documentation/20.0/applications/services/planning/field_service.html). An intervention is a shift, created from Planning, from a sales order, or from a helpdesk ticket. The shift carries the customer and, if it is billable, a sales order that belongs to that customer and contains a service. Publishing the shift is what the assignee sees. Materials and time land on the shift and are billed. Setting the service price to zero on the shift is how the manual says “do not invoice this service”; a material added on the sales order itself keeps its price.

Planning 20.0 also assigns materials to an employee so they ride onto the shift, and it can auto-plan field work. Map routing and a travel-time provider are not kernel objects.

Statera models the intervention as a reservation of a person and, when a tool is named, of that tool, over a half-open range. The worksheet is a TOML form (section 1), not a Studio view. Billing is a timesheet line, then an invoice, then the ledger.

### Approvals, three different mechanisms

| Mechanism | Where it lives in Odoo | Statera |
|---|---|---|
| Studio button steps | [Approval rules (19.0)](https://www.odoo.com/documentation/19.0/applications/studio/approval_rules.html) | A `button_gate` row. Order, exclusive, group. Delegation has an end date. No “forever” default: an empty end date is rejected. |
| Approvals app | Product page [odoo.com/app/approvals](https://www.odoo.com/app/approvals). No Approvals heading in the 20.0 release-note table of contents. | A request document: type, amount, requester, steps. The requester cannot be the sole approver of their own request. |
| PLM / time off | ECO stage approvers; time-off type approval mode | Out of S5 except where time off feeds the payroll export. |

`AgentGate.lean` already denies a commit above the ceiling without a human co-sign, and denies a revoked agent. S5 adds the document rule: the set of approvers who have approved a step does not contain the requester when the type says `no_self_approval`, and a user flagged exclusive cannot satisfy two steps.

### Rental and the overlap invariant

Sources: [Rental (19.0)](https://www.odoo.com/documentation/19.0/applications/sales/rental.html), [Rental (19.0, Dutch edition, pricing rules)](https://www.odoo.com/documentation/19.0/nl/applications/sales/rental.html), [Service rental products (19.0)](https://www.odoo.com/documentation/19.0/applications/sales/rental/service_products.html).

A rental order is quoted, confirmed, picked up, returned and invoiced in one app. Settings expose **Default Delay Costs** (late return), **Default Padding Time** (the minimum gap between two rentals of the same product), **Rental Transfers** (stock pickings), a minimum rental duration, and unavailability days. The Dutch edition of the pricing chapter states two rules used when a rental order is priced: only one price line is applied, and it is the cheapest. 20.0 release notes: changing the pricelist or the rental period on the order reprices existing lines; rental orders can be created from the flows that section continues into (the following lines were not required for this invariant). Hospitality and machine-rental industry packages in the same notes use the rental pricelist for seasonal prices. They are industry data, not a new kernel.

Padding time is a gap. It is not a proof that two serials were not promised. Statera’s invariant is on the **serial or the unique asset**, not on the product:

For a fixed `company_id` and `asset_id`, the confirmed reservations are half-open ranges `[start, end)`. Padding `p` is applied by storing `[start, end + p)`. Two ranges may touch at an endpoint. They may not overlap. A quantity product that is not serialized uses the same test on the integer still-available count, which is conservation, the inventory theorem, summed over the overlapping set.

```mermaid
flowchart TD
  q["Confirm reservation"] --> lock["Single writer locks the asset"]
  lock --> scan["Any confirmed range overlaps?"]
  scan -->|yes| deny["Reject"]
  scan -->|no| ins["Insert confirmed"]
  ins --> audit["Append audit link"]
```

SQLite has no `EXCLUDE` constraint. The single WAL writer is the constraint: the check and the insert run in one transaction. A Postgres mode, if S5 ever opens one, uses `SERIALIZABLE` and a GiST exclusion constraint as a second belt. The doctrine already says that.

---

## 5. Native AI, and why the gate is the product

### Odoo 19: the assistant that must not write

Source: [AI (19.0)](https://www.odoo.com/documentation/19.0/pt_BR/applications/productivity/ai.html), [AI fields (19.0)](https://www.odoo.com/documentation/19.0/ko/applications/productivity/ai/fields.html), and the Update-with-AI action in the [automation chapter](https://www.odoo.com/documentation/19.0/applications/studio/automated_actions.html).

Ask AI is a command-palette agent (Ctrl+K). It can answer, open a view, translate, summarise, and draft text. The manual says the standard agent **cannot change the database**: it does not create a lead and it does not alter data. It is also instructed not to show an error; if it cannot do the thing, it says it cannot.

An AI field is an ordinary field plus a prompt. Types offered in the add dialog: char, text, html, integer, float, monetary, date, datetime, boolean, many2one, tags. `/field` pulls other fields into the prompt. A button recomputes one field. A daily scheduled action fills empty AI fields. The same prompt can be hung on a property field without Studio. An automation can **Update with AI**, which requires the AI app, and can be told which related fields and which records to consider.

So 19.0 already has a write path. It is not the chat. It is the field button, the nightly fill, and the automation. None of those publish a monetary ceiling, a company allow-list, or a dry run that is proved not to commit.

### Odoo 20: an agent that writes, behind a credit meter and a checkbox

Release notes, AI section, [September 2026](https://www.odoo.com/odoo-20-release-notes):

- Every AI feature spends credits bought through IAP.
- Agents can update themselves, and can be started from automated and scheduled actions.
- Agents create records, including from an uploaded PDF, and update records.
- The database is connected through MCP.
- Default prompts take context and dynamic values.
- The agent asks with buttons.

The manual, fetched 2026-12-07:

- [AI agents (20.0)](https://www.odoo.com/documentation/20.0/applications/productivity/ai/agents.html). An agent has skills and sources. Skills carry the instructions and the tools. Sources are indexed documents. Creating an agent needs the AI app; some AI features work without it.
- [AI MCP server (20.0)](https://www.odoo.com/documentation/20.0/applications/productivity/ai/mcp_server.html). The database is the MCP server at `/mcp`. The client reads **or modifies** records. Default exposed tools: `AI Tool: Get Fields`, `Get Models`, `MCP Retrieve initial context`, `Search`, `Read group`. Every other server action is hidden until **Available in MCP** is ticked. **Readonly Tool** does not hide a tool. The manual says it only tells the client the tool may be called without a fresh user approval. Authentication is OAuth (internal users; DCR, if enabled, lets any client register) or an API key whose scope is MCP. Portal users are API-key only. Revocation is deleting that key. The documented “lookup and edit” prompt is: if a contact has no tax id, set one.

That last prompt is the whole criticism. The safety boundary is the user’s access rights plus a checkbox the client is free to treat as advice. There is no published proof that a simulate flag leaves the database unchanged, no euro ceiling, and no statement that a posted invoice is immutable to the agent. Company context is whatever the user can already see. IAP credits are a billing meter, not a safety bound. A self-updating agent is an agent that can edit its own instructions. `AgentGate.lean` theorem `agent_cannot_self_escalate` is the opposite statement: applying an action does not change the capability table.

Practitioner write-ups (Dynapps, October 2026; the Odoo blog of 24 September 2026) add colour: own OpenAI and Google keys go away, the external model reaches the database through MCP, and the in-app agent is described as asking before it writes. Those sentences are not the manual. The manual’s Readonly checkbox is the specification. Where a blog and the manual disagree, the manual wins.

### Statera

`statera mcp` already exists. `evaluate_agent_action` is the mirror of `evaluateAgentAction`. The decision order is fixed: revoked, company, model, posted-or-finalized mutation, simulate, live-commit disabled, ceiling without co-sign, otherwise commit. `applyAction` returns the previous live state for every decision except `allowCommit`, and it returns the capability list unchanged in every branch.

S5 does not add a second agent framework. It names the models the gate must be willing to see (`subscription.contract`, `subscription.invoice`, `payroll.run`, `helpdesk.ticket`, `rental.reservation`, `approval.request`) and refuses the rest by `denyModel`. A payroll post and a rental confirm are `post`. A chatter note is `draft`. A simulate of a mid-cycle price change returns the prorated minor units and the movements it would write, and `simulation_never_mutates_live` says the live state is the same `Nat` afterwards. The capability row is not a tool the model can call. There is no “update your own instructions” server action.

IAP is out of the core. A model call is an edge process with its own bill. The kernel’s ceiling is minor units of business effect, not tokens. Token cost can be logged. It cannot authorize a post.

```mermaid
sequenceDiagram
  participant C as MCP client
  participant G as AgentGate
  participant D as Live state
  C->>G: action, simulate_only=true
  G-->>C: AllowSimulate, draft diff
  Note over D: state unchanged
  C->>G: same action, human_cosigned, amount under ceiling
  G->>D: AllowCommit
  C->>G: mutate a posted move
  G-->>C: DenyPostedImmutable
```

---

## 6. Slice S5 data, proofs, schema

### Rust shapes

Money is `MinorUnits` (`u64` in the existing gate, matching `statera_core`). Instants are Unix milliseconds in the company timezone’s civil conversion, stored as UTC. Identifiers are `i64` primary keys, as in `statera-store`.

```rust
struct RecurringPlan {
    company_id: CompanyId,
    period_unit: PeriodUnit, // week | month | year. day is rejected
    period_count: u32,
    anchor: PeriodAnchor,    // period_start. a day-of-month anchor is a later pack
    close_after_days: u32,
    self_service: SelfService,
}

struct Contract {
    company_id: CompanyId,
    partner_id: PartnerId,
    plan_id: PlanId,
    state: ContractState, // quotation | in_progress | paused | payment_failure | churned | cancelled
    period_start: CivilDate,
    next_invoice_on: CivilDate,
}

struct ContractLine {
    contract_id: ContractId,
    product_kind: ProductKind, // service | goods
    recurring_minor: MinorUnits,
    one_off: bool,
}

struct CollectionLock {
    invoice_id: InvoiceId,
    state: LockState, // clear | unknown | failed
    provider_key: String,
}

struct PayrollMovement {
    company_id: CompanyId,
    run_id: RunId,
    personnel_number: String,
    wage_type: String,
    minutes: i64,
    amount_minor: i64, // signed; deductions negative
}

struct PayrollResultLine {
    // imported. never computed from a tariff table in core
    employee_id: EmployeeId,
    kind: ResultKind, // gross | net | wage_tax | employee_sv | employer_sv
    amount_minor: i64,
    source_digest: [u8; 32],
}

struct Reservation {
    company_id: CompanyId,
    asset_id: AssetId, // serial, room, or person
    start_ms: i64,
    end_ms: i64,       // exclusive, padding already applied
    state: ReservationState,
}

struct ButtonGate {
    model: String,
    button: String,
    step: u32,
    exclusive: bool,
    approver_group: String,
}

struct ExtensionField {
    namespace: String,
    model: String,
    name: String,
    ty: FieldTy,
}
```

`ContractState` uses Statera’s names on purpose. They match the published labels closely and they are not claimed to be Odoo’s selection keys.

### Theorem candidates

These are candidates for a new `proof/Operations.lean` (or an extension of the modules named). None of them are proved in this document.

| Candidate | Statement | Rests on |
|---|---|---|
| `period_invoice_unique` | Two commits with the same `(company, contract, period_start)` yield one invoice id | `Idempotency.lean` |
| `proration_bounded` | `floor(full * remaining / period) ≤ full` when `0 ≤ remaining ≤ period` and `period > 0` | integer division |
| `proration_goods_untouched` | A goods line’s invoiced recurring amount equals its full price in the period it is billed | definition in section 2 |
| `collection_unknown_blocks_scheduler` | A lock in `unknown` makes the generator a no-op for that invoice | same shape as simulate |
| `sepa_requires_mandate_and_eur` | A pain.008 instruction is admitted only with an active mandate and currency EUR | predicate, no XML library in Lean |
| `payroll_result_not_recomputed` | Posting a run copies `amount_minor` from the result line; the function has no tariff argument | prevents a PAP sneaking into the poster |
| `payroll_move_balances` | The imported lines of one employee sum to zero across debit and credit | `Ledger.lean` |
| `posted_payslip_freezes_contract_dates` | A version with a posted run cannot change `contract_start` or `contract_end` | 20.0 release note, made into a gate |
| `reservation_ranges_disjoint` | Confirmed ranges on one asset are pairwise disjoint as half-open intervals | new |
| `endpoint_touch_allowed` | `end_ms == other.start_ms` is not an overlap | new |
| `sla_hold_excluded` | Time spent in an excluding stage does not advance the deadline | new |
| `sla_failure_is_sticky` | Once `failed`, later reaching the stage does not clear `failed` | 19.0 manual |
| `no_self_approval` | The requester is not a satisfying approver when the type forbids it | extends `AgentGate` |
| `exclusive_approver_one_step` | One user does not satisfy two exclusive steps of one record | Studio rule |
| `agent_models_closed` | An action whose model is outside the capability list is `denyModel` | already proved; S5 only extends the list in Rust |
| `webhook_replay_same_draft` | The same HMAC body hash enqueues one draft | `Idempotency.lean` |

`ExtensionSafety` and `AgentGate` are not reopened to add these. New theorems go in a new module so a payroll change cannot weaken `posted_record_never_mutated`.

### SQLite (WAL, single writer)

Matches `crates/statera-store`: `company_id INTEGER NOT NULL` on every business table, minor units as integers, no floats. The writer is the serializer. Overlap and idempotency are unique indexes plus a transaction, not a trigger that swallows errors.

```sql
CREATE TABLE recurring_plan (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  period_unit TEXT NOT NULL CHECK (period_unit IN ('week','month','year')),
  period_count INTEGER NOT NULL CHECK (period_count > 0),
  close_after_days INTEGER NOT NULL CHECK (close_after_days >= 0)
);

CREATE TABLE subscription_contract (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  partner_id INTEGER NOT NULL,
  plan_id INTEGER NOT NULL REFERENCES recurring_plan(id),
  state TEXT NOT NULL,
  period_start TEXT NOT NULL,
  next_invoice_on TEXT NOT NULL
);

CREATE TABLE subscription_invoice (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  contract_id INTEGER NOT NULL,
  period_start TEXT NOT NULL,
  minor INTEGER NOT NULL,
  UNIQUE (company_id, contract_id, period_start)
);

CREATE TABLE collection_lock (
  invoice_id INTEGER PRIMARY KEY REFERENCES subscription_invoice(id),
  state TEXT NOT NULL CHECK (state IN ('clear','unknown','failed')),
  provider_key TEXT NOT NULL
);

CREATE TABLE sepa_mandate (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  partner_id INTEGER NOT NULL,
  iban TEXT NOT NULL,
  signed_on TEXT NOT NULL,
  active INTEGER NOT NULL CHECK (active IN (0,1))
);

CREATE TABLE payroll_result_line (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  run_id INTEGER NOT NULL,
  employee_id INTEGER NOT NULL,
  kind TEXT NOT NULL,
  amount_minor INTEGER NOT NULL,
  source_digest BLOB NOT NULL,
  UNIQUE (company_id, run_id, employee_id, kind)
);

CREATE TABLE reservation (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  asset_id INTEGER NOT NULL,
  start_ms INTEGER NOT NULL,
  end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
  state TEXT NOT NULL
);
CREATE INDEX reservation_asset ON reservation (company_id, asset_id, start_ms, end_ms);

CREATE TABLE extension_field (
  company_id INTEGER NOT NULL,
  namespace TEXT NOT NULL,
  model TEXT NOT NULL,
  name TEXT NOT NULL,
  ty TEXT NOT NULL,
  PRIMARY KEY (company_id, namespace, model, name)
);
```

Overlap is not a unique index. The transaction is:

```text
SELECT 1 FROM reservation
 WHERE company_id = ? AND asset_id = ? AND state = 'confirmed'
   AND start_ms < ?end AND end_ms > ?start
LIMIT 1;
-- zero rows: INSERT
```

`start_ms < end AND end_ms > start` is the half-open overlap test. Touching endpoints do not match. The test belongs next to the insert in one `BEGIN IMMEDIATE`. A second connection blocks on the WAL writer. That is the invariant.

Extension values for `text`, `int`, `minor` and `date` can live in a single `extension_value (company_id, field_id, record_id, value_text, value_int)` table with a check that exactly one value column is used. Dropping a field is a delete of that field’s value rows, and only after `dropped_non_empty` has been shown empty, which is the Lean condition.

Payroll result lines do not contain a tax-class column that the core interprets. Steuerklasse may be stored as an opaque attribute for the export file. The poster ignores it.

---

## Alternatives

### Option A — this specification (recommended)

Typed TOML and WASM on the existing extension gate, subscriptions and rental as proved state, German payroll as a file bridge, AI as the existing agent gate.

- Pros: the theorems already written stay true. No statute in the kernel. No Python `safe_eval`.
- Cons: no visual Studio parity on day one. The Steuerberater still runs Lohn.
- Decision: S5.

### Option B — port Odoo’s rule engine and the PAP into Rust

A `safe_eval` subset plus the 2026 PAP as a crate.

- Pros: a German payslip without DATEV.
- Cons: the PAP is a yearly BMF publication, ELStAM and DEÜV are moving XML schemas, and a wrong cent is a wage claim. The 4 December 2026 BMF letter already opens 2027. `Ledger.lean` cannot carry that churn.
- Decision: rejected for the core. A signed cartridge may wrap the official PAP later. It posts nothing by itself.

### Option C — embed OCA `subscription_oca`, `helpdesk_mgmt` and `payroll` via Pons

- Pros: the modules exist on the 19.0 branches, AGPL, and already generate invoices and tickets.
- Cons: AGPL stays out of the Rust binary (the connector note already says this). The `20.0` branches were empty on 2026-12-06. Pons cannot host a proof of the overlap invariant.
- Decision: acceptable as a transition sidecar. Not the S5 core.

## Risks

| Risk | Severity | Likelihood | Mitigation |
|---|---|---|---|
| A later reader treats UI labels as ORM keys and builds the wrong migration | High | High | Section “What the public record does not support” is normative |
| Proration disagrees with an Odoo database a tenant is leaving | Medium | High | Statera’s formula is documented; import stores Odoo’s invoiced amount as history and does not recompute it |
| DATEV rejects the CSV | Medium | Medium | The cartridge is versioned. The core only requires the four keys and a balanced return file |
| An agent prompt injects a posted-move edit through MCP | High | Medium | `DenyPostedImmutable` even with co-sign. Readonly is not a checkbox the model may ignore |
| SEPA pain version mismatch with the bank | Medium | Medium | Journal-level choice of `.001.02` or `.001.08`, the same split Odoo documents, validated before the file is stored |
| WAL checkpoint plus a long rental transaction blocks the writer | Low | Medium | The overlap transaction touches one asset. It does not scan the table |
| Work-entry contradiction hides a 20.0 behaviour | Medium | High | Time off and attendance are the inputs. No Planning-to-payroll bridge |

## Trace

| Requirement | Design | Existing code it must not bypass |
|---|---|---|
| Custom fields without a fork | TOML pack, append-only | `proof/ExtensionSafety.lean`, `crates/statera-core/src/extensions.rs` |
| Button and request approval | `ButtonGate`, no self-approval | `proof/AgentGate.lean` |
| One invoice per period | Unique key | `proof/Idempotency.lean` |
| One asset, one reservation | Half-open overlap in the writer transaction | `proof/Inventory.lean` for quantity products |
| German wages | Movement out, result in, balanced move | `proof/Ledger.lean` |
| Agent writes | Same gate, new model names only | `crates/statera-cli/src/mcp.rs` |

## Open questions

1. The transition into **Paused** was not on the pages read. Until it is, S5 implements pause as an explicit administrator action that freezes invoicing and keeps the contract in the MRR set, and records the gap in the manual as a gap.
2. The pain.008 page fetch returned an empty body. Before a file writer ships, that page is fetched again and the message sample is checked against a bank’s published XSD. No XSD is vendored from memory.
3. DATEV’s own Bewegungsdaten layout was not opened. The CSV is Statera’s. A certified layout is a cartridge.
4. The ITSG SV handbook was not opened. No DEÜV record is specified.
5. Whether Odoo 20 still materialises `hr.work.entry` after the release note that removed work entries is unanswered on purpose.

## Sources

Official Odoo, fetched or indexed for this file:

- https://www.odoo.com/documentation/19.0/applications/studio.html
- https://www.odoo.com/documentation/19.0/applications/studio/fields.html
- https://www.odoo.com/documentation/19.0/applications/studio/models_modules_apps.html
- https://www.odoo.com/documentation/19.0/applications/studio/automated_actions.html
- https://www.odoo.com/documentation/19.0/applications/studio/automated_actions/webhooks.html
- https://www.odoo.com/documentation/19.0/applications/studio/approval_rules.html
- https://www.odoo.com/documentation/19.0/applications/studio/pdf_reports.html
- https://www.odoo.com/pricing-plan
- https://www.odoo.com/documentation/19.0/applications/sales/subscriptions.html
- https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/closing.html
- https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/upselling.html
- https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/renewals.html
- https://www.odoo.com/documentation/19.0/applications/sales/subscriptions/automatic_payments.html
- https://www.odoo.com/documentation/19.0/de/applications/sales/subscriptions/reports.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/payments/batch_sdd.html
- https://www.odoo.com/documentation/19.0/de/applications/finance/accounting/payments/pay_sepa.html
- https://www.odoo.com/documentation/19.0/de/applications/finance/payment_providers.html
- https://www.odoo.com/documentation/19.0/de/applications/hr/payroll.html
- https://www.odoo.com/documentation/19.0/applications/hr/payroll/payroll_localizations.html
- https://www.odoo.com/documentation/19.0/de/applications/hr/payroll/salary_attachments.html
- https://www.odoo.com/documentation/19.0/id/applications/hr/time_off.html
- https://www.odoo.com/documentation/20.0/developer/reference/standard_modules/payroll/hr_salary_rule.html
- https://www.odoo.com/documentation/20.0/developer/reference/standard_modules/payroll/hr_payslip.html
- https://www.odoo.com/documentation/19.0/applications/services/helpdesk/overview/sla.html
- https://www.odoo.com/documentation/19.0/id/applications/services/helpdesk.html
- https://www.odoo.com/documentation/19.0/id/applications/services/helpdesk/advanced/track_and_bill.html
- https://www.odoo.com/documentation/19.0/applications/services/helpdesk/overview/reports.html
- https://www.odoo.com/documentation/19.0/zh_TW/applications/services/field_service/worksheets.html
- https://www.odoo.com/documentation/20.0/applications/services/planning/field_service.html
- https://www.odoo.com/documentation/19.0/applications/sales/rental.html
- https://www.odoo.com/documentation/19.0/nl/applications/sales/rental.html
- https://www.odoo.com/documentation/19.0/applications/sales/rental/service_products.html
- https://www.odoo.com/app/approvals
- https://www.odoo.com/documentation/19.0/pt_BR/applications/productivity/ai.html
- https://www.odoo.com/documentation/19.0/ko/applications/productivity/ai/fields.html
- https://www.odoo.com/documentation/20.0/applications/productivity/ai/agents.html
- https://www.odoo.com/documentation/20.0/applications/productivity/ai/mcp_server.html
- https://www.odoo.com/odoo-20-release-notes
- https://www.odoo.com/blog/odoo-news-5/meet-odoo-20-2439

Public community and payments:

- https://github.com/OCA/contract
- https://github.com/OCA/payroll
- https://github.com/OCA/helpdesk
- https://docs.stripe.com/api/idempotent_requests

German public authorities:

- https://www.bundesfinanzministerium.de/Datenportal/Daten/frei-nutzbare-produkte/Anwendungen/Programmablaufplan-2026/Programmablaufplan-2026.html
- https://www.bundesfinanzministerium.de/Web/DE/Themen/Steuern/Steuerarten/Lohnsteuer/Programmablaufplan/programmablaufplan.html
- https://www.bundesfinanzministerium.de/Datenportal/Daten/frei-nutzbare-produkte/Anwendungen/Programmablaufplan-2026/Programmablaufplan-2026-Anlage1.pdf?__blob=publicationFile&v=3
- https://www.bzst.de/DE/Unternehmen/ELStAM/ELStAM_Das_Verfahren/ELStAM_Das_Verfahren_node.html
- https://www.bzst.de/DE/Unternehmen/ELStAM/Downloads/Downloads_node.html?lv2=90790
- https://www.bzst.de/DE/Unternehmen/ELStAM/KV_PV_Arbeitgeber/kv_pv_arbeitgeber.html

Counted in the next session line: the links in this list. Pages that 404’d or returned an empty body are named in the dissent section and are not counted as verified reads.
