# Clean-room specification: accounting, fiscal close, bank sync

Document status: Draft
Version: 0.1
Date: 2026-12-07
Author: clean-room research pass (public sources only)
Reviewers: none yet

This file describes publicly documented Odoo 19.0 and Odoo 20.0 accounting behavior, and the Statera invariants that should make the published failure classes impossible. It is not a port of Odoo. It does not quote Odoo Enterprise (OEL-1.0) source. Where a formula is not in a public document or in the public LGPL `odoo/odoo` tree, it is marked **UNPUBLISHED**. A reconstruction is not offered in its place.

## 0. Dissent, before the spec

These premises in the request do not survive the public record. They are stated here so a later reader does not "correct" the spec back toward them.

1. **`hard_lock_date` was not introduced across 18, 19, and 20.** The Odoo 18 release notes add it once: "Lock dates wizard — Allow locking by journal type; add a hard lock date and exceptions management mechanism." ([Odoo 18 release notes](https://www.odoo.com/odoo-18-release-notes)). The same five fields are still on public `res.company` in both `19.0` and `20.0` ([`company.py` at 19.0](https://github.com/odoo/odoo/blob/19.0/addons/account/models/company.py), [`company.py` at 20.0](https://github.com/odoo/odoo/blob/20.0/addons/account/models/company.py)).

2. **There is no published numeric payment-matching score.** Odoo 19's user guide gives an ordered rule list (exact amount, early-payment discount, amount found in the label), then reconciliation models. ([Bank reconciliation, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/reconciliation.html)). Odoo 20 adds "Matching Rules" for payment tolerance and matching order ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)). The tolerance number, the order keys, and any weight vector are **UNPUBLISHED**.

3. **FinTS / HBCI is not an Odoo bank-sync provider on the 19.0 page.** The documented providers are Plaid, Yodlee, Salt Edge, Ponto, Enable Banking, and Basiq. ([Bank synchronization, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/bank_synchronization.html)). Odoo 20 adds Syncfy for Latin America and repeats Basiq for Australia. A FinTS client is a Statera connector candidate. It is not Odoo behavior.

4. **Germany is absent from the Odoo 20 localization list** on the release-notes HTML fetched 2026-12-07. The country heads run from Argentina through Vietnam and do not include Germany. The page also does not contain the strings DATEV, XRechnung, ELSTER, SKR03, GoBD, or ZUGFeRD. German behavior below is the Odoo 19.0 Germany chapter, plus the global accounting bullets that do apply to a German company (parent accounts, bank-origin rule, payment states, depreciation models, CTA, PAIN version moved to the payment method, Peppol GLN).

5. **ZUGFeRD 2.3 is not named** on the Odoo 19 electronic-invoicing page that was read. That page names Peppol send formats **BIS Billing 3.0, XRechnung CIUS, and NLCIUS**. ([Electronic invoicing, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/customer_invoices/electronic_invoicing.html)). Which XRechnung version string Odoo emits (3.0 versus 3.0.2) is **UNPUBLISHED** on that page.

6. **Odoo does not reject a locked date. It postpones it.** The year-end guide says a post on or before a lock date is rewritten to the day after the lock. ([Year-end closing, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/year_end.html)). Statera's proved kernel rejects (`closed_period_cannot_post` in `proof/Ledger.lean`). Copying the postpone behavior would weaken the GoBD story. This spec keeps the rejection.

7. **Slice S5 in `docs/ARCHITECTURE-MAP.md` is operations** (events, projects, HR, CRM, manufacturing). The ledger kernel is S1 and the German pack is S2. The tables in §10 extend the SQLite WAL store that already exists. They are not a new operations pillar, and they are not a Postgres cutover.

8. **Enterprise modules are not in the public tree.** `account_accountant`, `account_reports`, `account_asset`, `account_budget`, `account_consolidation`, and `account_online_synchronization` are absent from Community `addons/` (recorded in `docs/2026-12-06-odoo20-enterprise-delta-and-connectors.md` from the public tree). Their behavior here comes from user documentation and release notes. The reconciliation models, partials, full reconciles, statement lines, and lock dates below are public LGPL in `odoo/odoo`.

9. **Depreciation and elimination algebra are prose, not equations.** The asset guide names three methods and three computation modes. It does not give a day-count fraction, a remainder rule, or whether the declining factor is annual or per period. Consolidation names adjustment journals and three rate classes. It does not give the intercompany elimination lines. Both are **UNPUBLISHED**.

10. **"Odoo is certified GoBD-compliant" is Odoo's sentence**, on the Germany page. This pass did not read a BMF certificate. The taxpayer, not the software editor, is responsible. The same page says that.

## 1. What this specification is for

Problem. Odoo's accounting kernel is an imperative graph of journal items, partial links, lock dates, and report formulas. Public bug reports show that graph losing reconciliations, leaving a match number behind after the link is gone, and failing e-invoice sum rules by a cent.

Solution for Statera. Keep the double-entry kernel already proved in `proof/Ledger.lean`. Add the missing objects (statement line, partial link, lock tuple, depreciation board, deferral schedule, report line) as data whose illegal states do not type-check, with amounts in integer minor units.

Impact. A German company can close a year, import a bank file, match a payment, depreciate an asset, and emit an EN 16931 invoice without a silent rewrite of history. Live bank consent stays in a connector. It does not enter the ledger.

Assumption used throughout: Odoo 19.0 is the mature documented baseline (released 2025; release notes dated on the site as 2025). Odoo 20.0 was published September 2026 ([release notes](https://www.odoo.com/odoo-20-release-notes), [Meet Odoo 20, 2026-09-24](https://www.odoo.com/blog/odoo-news-5/meet-odoo-20-2439)). Behavior that exists only inside OEL source is out of scope until Odoo publishes it.

## 2. Source classes

| Class | May be used | What was actually used |
|---|---|---|
| Odoo user documentation 19.0 | Yes | Year-end, reconciliation, models, assets, deferrals, cash basis, report engine, Germany, multi-currency, bank sync |
| Odoo release notes 18, 19, 20 | Yes | Lock-date introduction (18), draft reconciliation (19), accounting delta (20) |
| `github.com/odoo/odoo` branches `19.0` and `20.0` | Yes, LGPL Community | `company.py`, `account_lock_exception.py`, `account_partial_reconcile.py`, `account_full_reconcile.py`, `account_reconcile_model.py`, `account_bank_statement_line.py`, `account_payment.py` (20.0) |
| OEL Enterprise tree | No | Not opened |
| OCA | Public, AGPL, not vendored | Pointed at by the 2026-12-06 delta note. Not re-cloned in this pass |
| Standards and practitioner reports | Yes | KoSIT release, Peppol BIS rounding link cited by an Odoo fix, Odoo forum threads, public GitHub issues |
| Sodi / SSTN production | No | Not contacted |

`account.reconcile.model` is Community in 19.0 and still present on `20.0` (HTTP 200 on the raw file). The bank-matching screen that applies it is documented as an Accounting app workflow and is sold with Enterprise bank reconciliation. The data model and the user guide are public. The widget's private JavaScript is not copied here.

## 3. Core accounting and the dynamic report engine

### 3.1 What Community already posts

A posted move is a balanced set of `account.move.line` rows. Statera already requires, in integers:

- sum of debits equals sum of credits
- a line is debit or credit, never both
- a posted move is immutable
- a line cannot belong to another company
- a locked period rejects the post

Those are `proof/Ledger.lean`. This section adds the report and close behavior that sits on top of that kernel.

Odoo 19 changed current-year earnings. Before 19, the result of year N was an implicit report line. From 19, the trial balance of year N+1 shows a dynamic line named **Result Brought Forward**. It is not a journal item. Income, expense, and appropriation accounts reset at the fiscal-year boundary. Balance-sheet accounts carry. The dynamic line is what keeps the trial balance balanced until someone posts an explicit appropriation entry dated on the last day of year N. Appropriation accounts (account type "current year earnings") appear at the bottom of profit and loss, do not change net profit, and only their counterparts (reserves, dividends payable) hit the balance sheet. ([Year-end closing, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/year_end.html), and the blog that page cites: [current-year earnings in Odoo 19](https://www.odoo.com/blog/business-hacks-1/how-to-manage-current-years-earnings-in-odoo-19-compared-to-previous-versions-2107)).

The fiscal year defaults to twelve months ending 31 December. A longer or shorter year is an explicit `account.fiscal.year` only after "Fiscal Years" is enabled. When that custom year ends, Odoo returns to the default last-day setting. Public `res.company` stores `fiscalyear_last_day` (default 31) and `fiscalyear_last_month` (default `'12'`).

Odoo 20 structural change, official: **account groups are gone**. Parent accounts structure the chart. Account codes are optional. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)). Statera's current `accounts` table uses `(company_id, code INTEGER)` as the primary key (`crates/statera-store/src/db.rs`). That key contradicts optional codes. §10 splits the stable id from the optional code.

### 3.2 Report engine (documented, not guessed)

The engine is documented as an accounting-report configuration, developer mode, under Configuration → Accounting Reports. ([Custom reports, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/customize.html)).

A report is either a **root** (generic: balance sheet, tax report) or a **variant** (a country report that points at a root). Opening the root from the menu shows a variant selector.

A line has a name and an optional **code**. A line holds one or more **expressions**. An expression has a label unique on that line, a computation engine, a formula, and sometimes a subformula. One line may mix engines.

| Engine | Formula | Subformula | Value |
|---|---|---|---|
| Odoo Domain | A domain over `account.move.line` | `sum`, `sum_if_pos`, `sum_if_neg`, `count_rows`. A leading `-` flips the sign. | Sum of balances, or the count of lines, or the count of distinct group-by keys |
| Tax Tags | A tag name, for example `A` | `base` or `tax` on a tax report | `(lines tagged +A) − (lines tagged −A)`. The `+` and `−` tags are created if missing |
| Aggregate Other Formulas | `CODE.LABEL` joined by `+ − * /` | `if_above(CUR(amount))`, `if_below`, `if_between`, `if_other_expr_above(LINE.EXPR, CUR(amount))`, `if_other_expr_below`, `cross_report(xml_id \| report_id)` | Arithmetic on other expressions. `if_between` clamps to the nearest bound. Currency codes are uppercase |
| Prefix of Account Codes | `21 + 10 - 5`, exclusions `21 + 10\(101, 102) - 5\(57)` | `C` or `D` suffix keeps the account only when its own balance is credit or debit. `21D\()` matches the literal prefix `21D` | Sum of balances of accounts whose code starts with the prefix |
| Prefix, by tag | `tag(25)` or `tag(module.tag_xmlid)`, combinable with prefixes | Same `C` / `D` and exclusions | Accounts carrying that tag |
| External Value | `sum` or `most_recent` | `rounding=X`, `editable`, joined by `;` | Rows in `account.report.external.value`, not move lines. Manual values are stored at the report's `date_to` |
| Custom Python | A function name | A key in the returned dict | Localization code. Not a formula language |

Columns each name an `expression_label`. Period comparison repeats every column once per period. Group-by is allowed only for non-stored related fields on the journal item. Deferred reports use dynamic lines and do not support that grouping. Consolidation of several companies onto one line is documented as grouping by account code after an account-mapping table. ([Consolidation, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/get_started/consolidation.html)).

Carry-over on a tax expression is a formula such as `if_below(EUR(0))`: only a negative amount carries. Blank means no carry.

Tax closing needs a tax group on each tax, plus a tax-payable account and a tax-receivable account. A tax can be hidden from the closing entry.

Odoo 20 adds an auditable **Cumulative Translation Adjustment** line on the balance sheet, the trial balance, and the general ledger, so that historical, average, and closing rates can still balance. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)).

Statera does not embed a Python engine. The engines that have a closed form (prefix, tag difference, aggregate, external value) are pure functions of posted integer lines. Domain search and custom Python stay outside the proved core.

### 3.3 Consolidation, as far as the guide goes

The 19.0 consolidation guide distinguishes companies (separate legal entities, consolidated) from branches (one legal entity, shared journals and taxes, not consolidated the same way).

Tools that are named:

1. **Account mapping.** Accounts in company A are mapped onto accounts in the consolidating company. The worked example maps five US income accounts onto one Belgian income account, and the report line must be grouped by account code or the five stay split.
2. **Multi-ledgers.** Each company's regular ledger excludes that company's consolidation-adjustment journals. The consolidating company's multi-ledger includes the other companies' adjustment journals and excludes its own regular ledger. A report opens on the statutory ledger. The multi-ledger has to be selected on purpose.
3. **Horizontal groups** show each company's contribution.
4. **Rates, by account class,** using the rates of the company currently selected:
   - equity: historical rate
   - profit and loss: average rate
   - other balance-sheet accounts: closing rate

Odoo 20: "Journals are now included instead of excluded in multi-ledger consolidation." That sentence reverses the 19.0 exclusion rule. A migration has to treat 19 and 20 as different ledger filters, not as a wording tweak.

Intercompany elimination (revenue against cost, investment against equity, minority interest, dividend elimination) is **UNPUBLISHED**. Statera must not invent those lines and attribute them to Odoo. If Statera posts eliminations, they are explicit balanced moves in an adjustment journal, proved balanced, and labeled as Statera's policy.

### 3.4 Budgets

Odoo 18 replaced budgetary positions and dates-on-lines with analytic budgets. ([Odoo 18 release notes](https://www.odoo.com/odoo-18-release-notes)). No separate 19.0 budget formula was fetched in this pass. `account_budget` is not in the Community tree. OCA `mis_builder_budget` is the open report path named in the 2026-12-06 delta note. A budget in Statera is a second report over the same posted lines (analytic tag, period, amount), not a second ledger.

### 3.5 Normative report requirements

- **FR-R1.** A report line's value is a pure function of posted lines, external values, and the expression. Acceptance: the same database and the same date window return the same minor-unit vector.
- **FR-R2.** Prefix `C` / `D` applies to the account's own balance, not to a single line. Acceptance: account `210001` balance −42 and `210002` balance +25, formula `21D`, result +25. This is the example in the 19.0 guide.
- **FR-R3.** Tax-tag value is `(+tag) − (−tag)`. Acceptance: a line tagged both ways contributes the difference, not the sum.
- **FR-R4.** A dynamic earnings plug is labeled as a plug. Posting the appropriation clears it. Acceptance: after the closing entry, the plug is zero and the trial balance still balances by journal items alone.
- **FR-R5.** Optional account codes never become the primary key. Acceptance: two accounts with a null code still have distinct ids and a parent link.

## 4. Lock-date hierarchy

### 4.1 The five dates

Public fields on `res.company` (identical names in 19.0 and 20.0):

| Field | UI string | Who it binds | Exception |
|---|---|---|---|
| `sale_lock_date` | Sales Lock Date | Journal type `sale` only | Yes |
| `purchase_lock_date` | Purchase Lock date | Journal type `purchase` only | Yes |
| `tax_lock_date` | Tax Return Lock Date | Any entry that has taxes. Set automatically when the tax closing entry is posted | Yes |
| `fiscalyear_lock_date` | Global Lock Date (the guide's "Lock Everything") | Every journal | Yes |
| `hard_lock_date` | Hard Lock Date | Every journal. Irreversible | No |

Soft fields are the tuple `SOFT_LOCK_DATE_FIELDS`. `LOCK_DATE_FIELDS` appends `hard_lock_date`. Help text on all five says the entry is postponed "in accordance with its journal's sequence." The violation test in `_get_violated_soft_lock_date` is `accounting_date <= lock_date`. The date is inclusive.

Effective lock for a journal, from `_get_user_fiscal_lock_date`:

```
lock = max(user_fiscalyear_lock_date, user_hard_lock_date)
if journal.type == 'sale':     lock = max(user_sale_lock_date, lock)
if journal.type == 'purchase': lock = max(user_purchase_lock_date, lock)
```

`_get_violated_lock_dates(accounting_date, has_tax, journal)` always checks fiscal year and hard lock, checks sale only for a sale journal, purchase only for a purchase journal, and checks tax only when `has_tax` is true. A general-journal entry with no tax can sit inside a sales lock and inside a tax lock. A general-journal entry with a tax cannot sit inside the tax lock. That is the hierarchy. The Odoo 18 forum answer that says the tax lock "blocks miscellaneous operations in addition to purchase and sales" matches this code: tax is about the presence of tax, not about a journal type. ([Odoo 18 lock-date FAQ](https://www.odoo.com/forum/help-1/odoo-18-lock-dates-frequently-asked-questions-263564)).

`user_hard_lock_date` is the max of `hard_lock_date` over the company and its parents (`parent_ids`). A child company cannot undercut a parent hard lock. Soft locks do not use that parent max in the function that was read. They go through `_get_user_lock_date`.

### 4.2 Exceptions

Model `account.lock_exception` (Community):

- `state`: `active`, `revoked`, `expired` (expired when `end_datetime` is in the past)
- `user_id` null means everyone
- `end_datetime` null means forever
- `lock_date_field` is one of the four soft fields. Hard lock is not a legal value
- `lock_date` is the date the exception moves the lock to
- `company_lock_date` is the company value at the time the exception was created
- `reason` is free text
- The guide says the exception is logged on the company chatter

The user-visible effective soft date is the company date, lowered by an active exception whose replacement date is earlier. Setting an exception "for everyone" and "forever" is how the guide removes a soft lock. The same gesture does nothing to a hard lock.

Bank sync uses the global lock as a fetch floor. If the journal already has transactions, Odoo records from the day after the last transaction. If a global lock is set, retrieval does not start inside it. ([Bank synchronization, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/bank_synchronization.html)).

Germany: the Taxable Supply Date realigns the invoice accounting date to the delivery date. If that period is locked, the guide says the entry posts in the current open period instead. ([Germany, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/fiscal_localizations/germany.html)). That is the postpone rule applied to VAT timing.

### 4.3 What Statera must not copy

Odoo will move the accounting date forward rather than refuse. For a GoBD book that is the dangerous behavior: the document date and the booked date diverge with no new user act. Statera already refuses. The lock tuple still has to be as fine as Odoo's, because a single boolean period cannot express "sales locked, purchases open, tax return filed."

Proposed effective predicate, evaluated before `post_move`:

```
violated(date, journal, has_tax) =
    date <= hard
    or date <= fiscal
    or (journal = sale     and date <= sale)
    or (journal = purchase and date <= purchase)
    or (has_tax            and date <= tax)
```

with soft dates already reduced by active exceptions, and `hard` never reduced. A violation returns the field name and the date. It does not rewrite `date`.

Setting `hard` to a date earlier than the stored hard lock is rejected. Clearing `hard` is rejected. That is the public help text: "irreversible and does not allow any exception."

### 4.4 Hash chain beside the lock

Odoo's older inalterability report hashes posted entries with SHA-256 per journal sequence, and once a journal is locked the feature cannot be turned off. ([Data inalterability, saas-17.4](https://www.odoo.com/documentation/saas-17.4/applications/finance/accounting/reporting/data_inalterability.html)). Odoo 18 says the audit trail was improved for the German GoBD certification. ([Odoo 18 release notes](https://www.odoo.com/odoo-18-release-notes)). Odoo 20 adds hashing of cash journals upon reconciliation. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)).

Statera already chains posted events with ML-DSA-65 (`proof/SecurityPqc.lean`, `audit_chain`). The lock date is a posting gate. The chain is the evidence that a posted row was not edited later. Both are required. A lock without a chain only stops new writes. A chain without a lock still allows a reversing entry inside a filed period.

## 5. Bank sync and reconciliation

### 5.1 Sync is a connector, not the ledger

Odoo 19 sync requires an Enterprise subscription. The browser talks to `https://production.odoofin.com/`. After the first fetch, journals sync every twelve hours. Some banks cannot auto-fetch; automatic sync is then turned off and the chatter records the error. Some institutions only return three months. Pending bank transactions are visible and cannot be imported. Posted ones can. Duplicates are detected by the same online transaction id, or by the same currency, amount, account number, and date. Provider credentials can be updated from Online Synchronization. The provider may ask for data that Odoo says is not stored on Odoo servers. Beta banks are unsupported. ([Bank synchronization, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/bank_synchronization.html)).

Documented providers:

| Provider | Coverage as stated |
|---|---|
| Plaid | United States and Canada |
| Yodlee | Europe |
| Salt Edge | Worldwide, per Salt Edge's coverage page |
| Ponto | Europe, with its own troubleshooting page |
| Enable Banking | Scandinavian countries |
| Basiq | Australia |
| Syncfy | Latin America, added in Odoo 20 |

FinTS / HBCI is not in that list. German file import of CAMT.053 is the offline path. Statera already parses CAMT and keys idempotency on `AcctSvcrRef` / `EndToEndId` (`crates/statera-store/src/german.rs`). That is the right core. A Ponto or Enable Banking client is a connector that emits the same statement-line records. It does not get its own tables in the ledger.

Odoo 20 bank rule, official and load-bearing: **every journal item that hits a bank account comes from a bank transaction.** Manual miscellaneous entries onto the bank account stop being the normal path. Statement validation reports balance inconsistencies. A bank reconciliation summary report lists reconciled and unreconciled transactions as of the period end. "Run Auto Reconciliation" retriggers matching. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)). A practitioner reading of the same notes: payment registration no longer posts an outstanding-payments entry unless outstanding accounts are configured; the bank match is what posts the cash. ([much consulting, checked on an Odoo 20 Enterprise database, November 2026](https://muchconsulting.com/blog/odoo-2/odoo-20-purchase-to-pay-199)). Treat the second sentence as a practitioner report, not as a field this pass read.

### 5.2 Statement-line state machine (public Community)

`account.bank.statement.line` creates a journal entry. The entry has:

- one **liquidity** line on the journal's bank or cash account
- one **suspense** line on `journal.suspense_account_id`, until the line is fully matched
- zero or more **other** lines (the counterparts)

The guide: the suspense account is replaced by the counterpart account when the line is fully reconciled. ([Bank reconciliation, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/reconciliation.html)).

`_compute_is_reconciled` (19.0 `account_bank_statement_line.py`):

- residual is the signed amount still open, in the line's currency
- if there is no suspense line, residual is the negation of the statement amount (foreign currency if set, else company amount)
- if the suspense account is reconcilable, residual is the sum of suspense `amount_residual_currency`
- otherwise residual is the sum of suspense `amount_currency`
- `is_reconciled` is true when there is no residual left, or when there is no suspense line and the entry is otherwise considered matched
- the code requires exactly one suspense line when a suspense line exists ("the journal entry must always have exactly one suspense line")

`amount_residual` is declared `fields.Float`. That is a public defect relative to Statera's integer kernel. The spec does not preserve the float.

Odoo 20 renames the "Allow Reconciliation" checkbox to **Payment Reconciliation**. It controls whether open items of that account are suggested in bank matching, and whether an exchange-difference entry is expected. Manual reconciliation is allowed on any account. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)).

States Statera should store, as an enum, not as a float residual checked in the UI:

```
imported        liquidity + suspense, residual = −amount, no partials
partial         other lines exist, residual ≠ 0, partials exist
reconciled      residual = 0, suspense gone or zero, is_reconciled
```

A transition that deletes a counterpart line on a different statement line is forbidden. See failure F1.

### 5.3 Matching rules that are actually published

If the statement line has no partner, Odoo compares the label to Number, Customer Reference, Bill Reference, and Payment Reference of invoices, bills, and payments.

If a partner is set, matching uses the amount, in this order:

1. Exact match
2. Discounted match, for payment terms with an early-payment discount
3. Amount in label, when the invoice amount occurs inside the label

Then automated reconciliation models, in `sequence` order. The first automated model that matches wins. A model matches only when every condition holds. Empty conditions match everything. ([Reconciliation models, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/reconciliation_models.html), and the model file).

Model `account.reconcile.model` fields that define the match:

- `trigger`: `manual` or `auto_reconcile`
- `sequence`
- `match_journal_ids`, `match_partner_ids`
- `match_amount`: lower-or-equal, greater-or-equal, or between, with `match_amount_min` and `match_amount_max`
- `match_label`: contains, not-contains, or `match_regex`, with `match_label_param`
- `mapped_partner_id` for partner mapping when the counterpart has a partner and no account

Counterpart line `account.reconcile.model.line.amount_type`:

| Value | Meaning in the guide and the field help |
|---|---|
| `fixed` | A constant. Help text: negative is a debit, positive is a credit |
| `percentage` | Percent of the **remaining** balance. Default type. Default amount string `'100'` |
| `percentage_st_line` | Percent of the **statement line total**, ignoring what is already matched |
| `regex` | A capture group in the label. No delimiter. Decimal comma is a documented case |

At least one of partner or account is required on the counterpart. Partner without account is the partner-mapping case. Default models in most localizations are Internal Transfers (both journals must use it), Bank Fees (label contains "Bank Fees", remainder to the fee account), and Cash Discount.

Odoo 20 adds a separate **Matching Rules** object for payment tolerance and match order, analytic distribution on a write-off created during reconciliation, and batch actions on statement lines. The tolerance formula is **UNPUBLISHED**. Statera should store tolerance as an explicit minor-unit bound on the company, default 0, and never as a hidden percent inside the matcher.

There is no score. A candidate either matches a rule or it does not. Ties are broken by sequence, then by the documented order above.

### 5.4 Partials, fulls, and the match graph

Public models:

`account.partial.reconcile`

- `debit_move_id`, `credit_move_id` — the two journal items, both required
- `full_reconcile_id` — set when the two sides close
- `exchange_move_id` — the exchange-difference move, if one was created
- `amount` — always positive, company currency
- `debit_amount_currency`, `credit_amount_currency` — always positive, in each line's currency
- `max_date` — max of the two line dates, used by aged reports
- `company_id` — the invoice's company if either side is an invoice, else the credit line's company
- `draft_caba_move_vals` — JSON of the draft cash-basis entry, so a later post can see whether the draft is still valid

`account.full.reconcile`

- `partial_reconcile_ids`
- `reconciled_line_ids`

`_update_matching_number` treats partials as edges of an undirected graph. Each connected component gets a number, the minimum partial id in the component after merges. The stored `matching_number` is:

- the full reconcile id, as text, when `full_reconcile_id` is set
- otherwise `'P' || component_number`

Lines with no remaining partial get `matching_number = false`.

That graph is why one unreconcile can affect every other partial that shares a line. The data model allows it. The bug is doing it by surprise. See F1 and F2.

Partial versus full, from the guide:

- Statement amount **less** than the invoice: the statement line is fully reconciled. The invoice stays open for the difference, unless the user marks it fully paid (a write-off).
- Statement amount **greater** than the invoice: the statement line stays partially open. The remainder is matched like any other amount.
- Draft invoices can be matched. Exchange and cash-basis moves are created in draft alongside the reconciliation and post when the original document posts. ([Odoo 19 release notes](https://www.odoo.com/odoo-19-release-notes) and the reconciliation guide).

Netting (AP/AR offset) without a bank line is a separate screen: Accounting → Reconcile. If the two sides differ, the user chooses allow-partials, a reconciliation model, or a manual account. That posts a new balancing move.

Odoo 20 payment states, read from public `account_payment.py` on `20.0`:

`draft`, `paid`, `reconciled`, `canceled`, `rejected`.

The release notes describe the rename as In Process → Paid and Paid → Reconciled. A filter written against 19's `paid` matches a different set after the upgrade. The compute sets `reconciled` when the payment is matched to bank activity, and `paid` before that. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)).

Odoo 20 also moves the outgoing PAIN version from the journal to the payment method. Germany's documented credit-transfer format remains the one in the 19.0 pay-SEPA page: default `pain.001.001.03`, Germany `pain.001.003.03`, Switzerland `pain.001.001.03.ch.02`. ([Pay by SEPA, German 19.0 guide](https://www.odoo.com/documentation/19.0/de/applications/finance/accounting/payments/pay_sepa.html)). Direct debit defaults to `pain.008.001.02`, with a 2023 version selectable on the journal in 19.0. ([SEPA Direct Debit, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/payments/batch_sdd.html)). Whether 20's "payment method level" still offers `pain.001.003.03` for Germany was not on the release notes. **UNPUBLISHED** which pain revision a German company gets by default in 20.

### 5.5 Cash-basis tax

Tax exigibility `Based on Payment` posts tax to a transition account until reconciliation. The guide's example is a 1,000 sale with 15% cash-basis tax. ([Cash basis taxes, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/taxes/cash_basis.html)).

Invoice, customer journal:

| Account | Debit | Credit |
|---|---:|---:|
| Receivable | 1,150 | |
| Income | | 1,000 |
| Tax transition | | 150 |

The tax report is empty at this point.

Payment, bank journal: debit bank 1,150, credit receivable 1,150.

On reconciliation, the cash-basis journal (short code CABA) posts:

| Account | Debit | Credit |
|---|---:|---:|
| Income | 1,000 | |
| Tax transition (temporary) | 150 | |
| Income (base received) | | 1,000 |
| Tax payable | | 150 |

The two income lines are intentionally neutral. They exist so the tax report sees a base. The guide recommends a dedicated Base Tax Received Account so the real income account stays clean.

`_collect_tax_cash_basis_values` on the partial computes a **percentage** of the invoice that this partial settles, a **payment rate**, and a **settlement date** (the date used on the cash-basis move). The percentage formula itself is **UNPUBLISHED** in the user guide. The invariant that is safe to prove without that formula: the sum of cash-basis tax over all partials of one invoice equals the invoice tax, in minor units, and no partial recognizes more tax than remains.

A draft cash-basis move is stored in `draft_caba_move_vals`. If the invoice's fundamental values change before post, the comment in the model says the partial may have to be redone. Statera should refuse to post a stale draft rather than recompute it silently.

### 5.6 Exchange differences

Configuration, from the multi-currency guide: a dedicated journal, a gain account, a loss account. A payment collected after the invoice, at another rate, posts the difference automatically. ([Multi-currency, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/get_started/multi_currency.html)).

The partial stores `exchange_move_id`. The amount fields are positive in each currency. The guide does not give the rounding convention (which rate, which date, who keeps the cent). **UNPUBLISHED.**

Odoo 20: exchange gain and loss are one line per invoice, expandable to the calculation. Conversion rates are shown when registering a foreign-currency payment. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)).

Public fixes that show the failure shape, without copying their patches:

- Reconciling an invoice and a payment in a foreign currency on two dates adds an exchange line. The bank-matching widget then sees more than one reconciled line and opens the statement instead of the move. ([odoo/odoo#207968](https://github.com/odoo/odoo/pull/207968)).
- Anglo-Saxon, FIFO, real-time valuation: a vendor bill dated on a later rate than the receipt generates an exchange entry even though a draft valuation correction still exists. The expected behavior in the report is to wait. ([odoo/odoo#195073](https://github.com/odoo/odoo/pull/195073)).
- Bill before receipt, foreign currency, real-time valuation: the exchange difference lands on the generic exchange account instead of the stock valuation account. ([odoo/odoo#206095](https://github.com/odoo/odoo/pull/206095)).

Statera invariant: an exchange move is a balanced integer move; unlinking the partial reverses that move in the same transaction; an exchange move is never a candidate for "the" invoice link; unrealized revaluation is a separate, dated, reversible move, not a mutation of the original invoice.

### 5.7 Write-off

A write-off is a counterpart line created by Set Account or by a reconciliation model, for the unmatched remainder. Odoo 20 allows an analytic distribution on that line. The guide's example is a 103 payment against a 100 bill, with 3 sent to bank fees by the Bank Fees model.

Marking a short payment as "fully paid" writes off the invoice residual. Marking it back as "partial payment" reopens it. Both are explicit user acts. A tolerance greater than zero is a company setting that must be visible on the match, not a silent extra write-off.

## 6. Assets and deferrals

### 6.1 What the asset guide actually specifies

Assets are an Enterprise-documented flow. The public guide is the behavior contract. ([Fixed assets, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/vendor_bills/assets.html)).

An asset account has type Fixed Assets or Non-current Assets. `Automate Asset` is one of: no automation, create the board in draft, or create and validate. `Manage Items` means the invoice-line quantity is the number of assets. A model linked to the account forces the method.

Creation is manual, or from a posted journal item (Create Asset), or from a vendor bill when the expense account is an asset account. Compute Depreciation builds the board in draft. Confirm schedules posting. The server, for deferrals, checks once a day, so a draft recognition can sit for up to 24 hours. The asset guide says depreciation entries are generated in draft and posted over the life. It does not say they post themselves the same night. Do not conflate the two schedulers.

Fields that are named:

- Original Value, Acquisition Date
- Not Depreciable Value (salvage)
- Book Value = Original Value − Accumulated Depreciation
- Method: Straight Line, Declining, Declining Then Straight Line
- Duration in months or years
- Computation: No Prorata, Constant Periods, Based on days per period
- Prorata Date
- Declining Factor, per year, on the model
- Not Depreciable Value Percent, on the model
- Accounts: fixed asset, accumulated depreciation, expense
- Journal, analytic distribution
- Depreciated Amount at import (already depreciated before Odoo)

Methods, in the guide's words, turned into the only arithmetic those words support. These are readings. They are not a published formula sheet.

Let `D = original − salvage`, `D > 0`, `n` the number of planned entries, `f` the declining factor.

**Straight line.** "Divides the initial depreciable value by the number of depreciations planned. All depreciation entries have the same amount."

```
dep_k = D / n    for k = 1..n
```

The guide does not say which entry receives the rounding remainder. **UNPUBLISHED.** Statera puts the remainder on the last entry so the sum is exactly `D` in minor units.

**Declining.** "Multiplies the depreciable value by the Declining Factor for each entry. Each depreciation entry has a lower amount than the previous entry. The last depreciation entry does not use the declining factor but has an amount corresponding to the remaining depreciable value."

The phrase "lower than the previous" rules out multiplying the original `D` by the same factor every period. The consistent reading is declining balance on the residual, with the last entry forced to the residual:

```
R_0 = D
dep_k = R_{k-1} * f          for k = 1..n-1
R_k   = R_{k-1} − dep_k
dep_n = R_{n-1}
```

Whether `f` is applied per year and then spread across months, or applied once per board line, is **UNPUBLISHED**. The model field says "per year". A monthly board with an annual factor would over-depreciate if `f` is applied twelve times unchanged. Statera must take the factor as annual and prorate by the computation mode, and must prove `dep_k ≤ R_{k-1}` and `sum dep = D`.

**Declining then straight line.** Declining, but each entry is at least the straight-line amount on the remaining life. Reading:

```
dep_k = max(R_{k-1} * f_period, R_{k-1} / periods_left)
```

with the last entry again equal to whatever remains. The guide says this produces fast depreciation first and a constant amount afterward. The switch point is the first period where straight-line on the remainder exceeds the declining amount.

**Computation modes** are named and not quantified. No Prorata means the first period is full. Constant Periods and Based on days per period change the first and last amounts. The day-count fraction (30/360, actual/actual, inclusive) is **UNPUBLISHED**. Deferral day-count is published and is specified in §6.3. Asset day-count must not be silently copied from the deferral rule until Odoo publishes it.

Odoo 20: asset models become **depreciation models** (calculation only). Rates and float numbers are allowed. Asset configuration moves onto the asset account. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)). "Rates and floats" in a ledger that is integer-only means the rate is a rational input and the posted amount is still minor units. A float column in the journal is rejected.

A third-party page claimed multiple depreciation boards per asset (local GAAP and IFRS). That sentence was not in the official accounting section fetched here. It is not a requirement.

### 6.2 Modification, sale, disposal

Modify Depreciation offers four acts.

**Dispose.** Date, loss account, optional note. Asset becomes Closed. A disposal move is posted to the loss account. The guide does not give the lines. The balanced shape Statera should post, which is ordinary double entry and not an Odoo quote:

```
Dr accumulated depreciation    (posted depreciation to date)
Dr loss                         (book value, if scrapped for nothing)
    Cr asset account            (original value)
```

If those lines do not balance, the post is rejected. Odoo may include extra analytic or tax lines. That detail is **UNPUBLISHED**.

**Sell.** Date, customer invoice, invoice line, loss account. Asset becomes Closed. Gain or loss is book value versus the invoice amount net of tax. The guide does not show the move. Same rule: Statera posts an explicit balanced move, linked to the invoice line, and does not hide the gain inside the depreciation board.

**Re-evaluate.** A new residual depreciable amount, a new salvage, a new duration, a gross-increase account, a counterpart (revaluation surplus or gain/loss), depreciation and expense accounts. A decrease posts one value-decrease move and recomputes unposted board lines. An increase creates a second asset, reachable from Gross Increase Asset. Posted board lines stay posted.

**Pause.** Depreciation is On Hold from a date and can resume. Paused periods do not post. The guide does not say whether the end date shifts. **UNPUBLISHED.** Statera should shift the remaining board forward and keep the depreciable total unchanged. That choice is Statera's, and it has to be written down as policy.

Import: `Depreciated Amount` is the amount already taken before the asset entered the system. The board starts from `D − already`.

### 6.3 Deferred revenue and deferred expense

The two guides are symmetric. Revenue example: 1,200 for a year, recognized monthly. Expense example: 1,200 of insurance, same shape. ([Deferred revenues, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/customer_invoices/deferred_revenues.html), [Deferred expenses, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/vendor_bills/deferred_expenses.html)).

Settings: a journal, a balance-sheet account (current liability for revenue, current asset for expense), generate on validation or manually grouped, and a basis.

**Days.** The amount is split by the number of days in the period, start and end inclusive. A 1,200 invoice over a non-leap year is about 1,200/365 per day, so January and February differ. The guide's own illustration is approximate ("~$102" and "~$92"). Statera uses integer minor units and largest-remainder so the parts sum to the invoice.

```
inclusive_days = end − start + 1
raw_i = amount * days_in_bucket_i
share_i = raw_i / inclusive_days, remainder to the last bucket
```

**Months.** Each full month is an equal share `amount / n`. A start on the 15th is described as 50 for a 100 monthly share. That is an illustration of "half", not a proof that the 15th of a 31-day month is exactly one half. The published rule is "prorated to the number of days in that month." Use the days method inside the partial month, and give every full month `amount / n`.

**Full months.** A started month counts as a whole month. The last month counts as whole only when the period ends on the last day of that month. The guide's point is that a start on the 15th still recognizes a full monthly share, so a 12-month contract does not grow a 13th recognition month.

On validation, one move dated with the invoice moves the amount from income (or expense) to the deferral account. Later moves move it back, month by month.

The manual grouped method is different and easy to implement wrongly. At each month end the system posts the **cumulative** recognition since inception, and the next day reverses that entire entry. The guide's three-invoice example (1,200, 600, and one not started), Months basis:

January 31:

- income −2,400 (cancel all three invoices, including the one not started)
- income +150 (1/12 of 1,200 and 1/12 of 600)
- deferral +2,250

February 1: the exact reverse.

February 28: income −2,400, income +300, deferral +2,100, reversed on 1 March.

December: no entry. The reversals mean the invoices are recognized once, not twelve times.

A Statera implementation that posts only the month's delta is easier to audit and is not what Odoo posts in grouped mode. If compatibility with that report is required, the cumulative-plus-reversal shape has to be reproduced exactly, including the "not started" invoice inside the cancellation line. Prefer the delta method unless a filed report already depends on the reversal shape. That is a policy choice, and it should be visible.

Odoo 20 practitioner notes mention a yearly periodicity next to monthly. The official release notes fetched here do not say "yearly deferral." Do not treat yearly as specified until it is on an Odoo page.

Recognition moves are ordinary balanced moves. Their sum, in minor units, equals the deferred amount. A move dated inside a lock is rejected, not slid forward.

## 7. German and EU fiscal compliance

### 7.1 What the Germany chapter installs

([Germany, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/fiscal_localizations/germany.html)).

Installed with the localization:

| Technical name | Role |
|---|---|
| `l10n_de` | Chart, taxes, fiscal positions. Audit trail on, for GoBD |
| `l10n_de_reports` | Balance sheet, profit and loss, tax return, EC sales list, Intrastat, DATEV export actions |
| `l10n_de_pos_cert` | TSE via Fiskaly |
| `l10n_de_pos_res_cert` | Restaurant POS rules |

Installed by hand: `l10n_de_reports_elster`, electronic UStVA to the Finanzamt.

SKR03 is the default chart on a new Odoo Online database. SKR04 is the other package. Switching package after any journal item exists is refused. A new company is required. Statera's `clean_room_de_skr03_accounts()` is a small public subset (cash, bank, receivables, VAT 7 and 19, payables, a few expenses, revenue 0/7/19). It is not the DATEV chart. The full chart has to arrive as a signed data pack, not as code copied out of `l10n_de`.

`account_storno` is optional for DE (with AT, CH, IT) and mandatory for a different country set. Germany can post negative-amount reversals instead of swapped debit and credit. Statera's reversal theorem swaps debit and credit. A German Storno mode has to be an explicit company flag that still produces a balanced move. It is not the default.

### 7.2 UStVA, ZM, Intrastat, OSS

UStVA is the tax report variant, submitted when `l10n_de_reports_elster` is installed and the company has a VAT id and a Steuernummer. Test mode is the system parameter `l10n_de_reports_elster.elster_proxy_mode = test`. After a real submission the chatter holds a CPA005 TXT file and the XML. The guide says data is sent to Elster on submit. It does not publish the ERiC field map. **UNPUBLISHED.**

EC Sales List (Zusammenfassende Meldung) is named as a German report. The line types practitioners file are intra-Community supply (L), triangular (D), and other services (S), in whole euros, per customer VAT id. That classification is German tax law (§ 18a UStG). The Odoo Germany page does not spell the L/D/S codes. Do not claim Odoo emits a particular CSV dialect until a public Odoo page shows it.

Intrastat, generic 19.0 guide: enabled in settings, default transaction codes for invoices and refunds, one report line per invoice line, export PDF, XLSX, or XML. ([Intrastat, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/intrastat.html)). Commodity codes, regions, and the German XML dialect are localization data. Not re-derived here.

OSS / IOSS: not a section of the Germany page that was read. Distance sales of goods to EU consumers, and imported low-value goods, are Union schemes with their own VAT return. Statera should model them as fiscal positions (destination country rate, OSS tax accounts, a separate return), not as a flag on the domestic 19% tax. The Odoo click-path for OSS was not verified in this pass. **UNPUBLISHED** as an Odoo procedure.

Odoo 20 global tax rule that does affect Germany: a tax is allowed only inside its own fiscal position. A default tax that does not belong to the invoice's fiscal position is removed even when no replacement exists. ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes)). An export invoice can lose its domestic VAT and also fail to gain the 0% export tax, if the mapping is incomplete. That is a migration test, not a feature to imitate by deletion.

### 7.3 XRechnung, Peppol BIS 3.0, ZUGFeRD

Odoo 19 generates the electronic invoice from Send on a confirmed invoice. Peppol registration is described as free and available in Community. Odoo acts as access point and SMP. Germany is in the eligible country list. Send formats named: **BIS Billing 3.0, XRechnung CIUS, NLCIUS**. ([Electronic invoicing, 19.0](https://www.odoo.com/documentation/19.0/applications/finance/accounting/customer_invoices/electronic_invoicing.html)).

Odoo 20 adds GLN on delivery contacts for Peppol, and says onboarding for e-invoicing was improved. It does not, in the fetched notes, bump a CIUS version.

ZUGFeRD 2.3 / Factur-X (PDF/A-3 with embedded CII) is a public standard Statera may emit. It was not named on the Odoo pages read here. Do not document it as Odoo 19 or 20 behavior.

The mathematical checks that actually reject files are the EN 16931 Schematron rules. Peppol's own rounding note is what an Odoo fix cites. ([Peppol BIS Billing 3.0, rounding](https://docs.peppol.eu/poacc/billing/3.0/bis/#_rounding)). KoSIT's XRechnung Schematron 2.6.0, released 2026-08-31, states it is compatible with XRechnung 3.0 and uses Peppol BIS Billing 3.0.21. ([itplr-kosit/xrechnung-schematron v2.6.0](https://github.com/itplr-kosit/xrechnung-schematron/releases)).

Identities Statera must prove on the integer tax summary before XML is written. Business terms use the EN 16931 names. The rule codes are the public Schematron identifiers practitioners see on rejections:

- **BR-CO-10.** Sum of line net amounts = `LineExtensionAmount` (BT-106).
- **BR-CO-15.** Tax-inclusive amount = tax-exclusive amount + tax total.
- **BR-CO-16.** Amount due for payment (BT-115) = invoice total with VAT (BT-112) − paid amount (BT-113) + rounding amount (BT-114).
- Line net = quantity × (net price / base quantity) + charges − allowances, with the unit price not rounded away before this product. An Odoo fix stopped rounding unit prices to two decimals for this reason. ([odoo/odoo#121864](https://github.com/odoo/odoo/pull/121864)).
- **BR-DE-15.** Buyer reference (BT-10, Leitweg-ID for a public buyer) is present when the CIUS requires it.
- **BR-DE-21.** CustomizationID matches the XRechnung version the recipient accepts.

German B2B e-invoicing is mandatory in stages; the public-sector XRechnung path is the one Odoo documents. Statera already builds an XRechnung UBL from `summarize_de_invoice`. The gap is the Schematron identities above, not another XML template.

### 7.4 DATEV EXTF and GoBD

Official export, from the general ledger actions menu:

**DATEV DATA (zip)**, for the tax advisor's DATEV Rechnungswesen:

- `EXTF_customer_accounts.csv`
- `EXTF_vendor_accounts.csv`
- `EXTF_accounting_entries.csv`, including GUIDs that point at the ATCH files

**DATEV ATCH (zip)**, uploaded with DATEV Belegtransfer:

- the invoice and bill files for the period
- `document.xml` assigning a GUID per file

Customer invoice files must have been produced by Send. Vendor bill files must have arrived by mail alias or Upload. The column layout, header version, encoding, and BU-Schlüssel table are **UNPUBLISHED** on this page. Third-party apps advertise EXTF header version 700 and Buchungsstapel. That is their contract, not a sentence on the Odoo page. Statera's existing DATEV CSV is a clean-room subset. It should grow only from the public DATEV format description, and each column should cite that description when it is added. This pass did not open the DATEV format PDF.

GoBD, as the Germany page explains it: the BMF principles from November 2014, in force from January 2015, amended in 2019 and January 2020. Keywords the page uses: traceable, verifiable, true, clear, continuous. Posted entries are not edited or deleted in the application. Numbering has no gaps. The taxpayer keeps backups, including the ten-year retention case. The software editor is not the party who owes the books.

Access levels the page names: Z1 direct access, Z2 mediated access, Z3 handover of data. Z3 does not mandate a format. CSV and XLS are what Odoo says it supports. An XML GoBD format is recommended by the administrative guidance the page paraphrases, and is not binding. Statera's audit chain plus a CSV/XML dump of posted moves is the Z3 story. It is not a claim of certification.

Odoo 20 cash-journal hashing on reconciliation is an extra chain point for a cash book. Statera should hash the statement-line reconcile event the same way it hashes a post.

### 7.5 SEPA

Vendor payments: enable SEPA credit transfer, generate the XML, upload it to the bank, import the statement, reconcile. Formats in §5.4. Customer collections: mandate, `pain.008`, euro amounts, creditor identifier. EPC QR on invoices is a separate setting and is available for Germany. ([EPC QR, 19.0](https://www.odoo.com/documentation/19.0/nl/applications/finance/accounting/customer_invoices/epc_qr_code.html)).

Odoo 20 pay-from-Odoo is a PISP initiation with one signature, single or batch. It is a connector. The ledger still sees a statement line. A PISP payment that never returns a bank transaction must not look like a reconciled payment. The new state name `paid` means "sent", and `reconciled` means "matched". Keeping those two states distinct is the whole point of the rename.

## 8. Failure modes and the theorems that kill them

Each row is a public report, then a Statera invariant. The invariant is about Statera. It does not claim Odoo already satisfies it.

### F1. Unreconcile one partial, lose all of them

[odoo/odoo#279278](https://github.com/odoo/odoo/issues/279278), opened 2026-07-30, confirmed by the reporter on 19.0 with only the `account` app. Four partial payments on one bill. Unreconcile asks to remove one. All four disappear, the bill returns to not paid, and the chosen statement line's counterpart is deleted and replaced by a fresh suspense line. The reporter's reading, which matches the public file structure this pass saw: `js_remove_outstanding_partial` unlinks one partial, `_update_matching_number` rebuilds the whole component, and `_synchronize_to_moves` on the statement line deletes every "other" line when a watched field is written, unless `skip_account_move_synchronization` is set. The reconcile path sets that flag. The unreconcile path, the reporter says, does not.

**Theorem `unreconcile_is_local`.** Deleting partial `p` removes `p` only. Every other partial whose lines are untouched remains. No statement line except those that lose `p` may change its counterpart accounts. The suspense line is recreated only on a statement line that is no longer fully matched.

### F2. Orphan `matching_number` after the full reconcile is gone

[odoo/odoo#266543](https://github.com/odoo/odoo/pull/266543), closing issue 264790. Unlinking `account.full.reconcile` can leave `matching_number` equal to the deleted id, while `full_reconcile_id` is false, no partial remains, and `amount_residual` is the full open amount. The UI still paints the line as reconciled. The pull request says a production database accumulated 142 such lines in about 13 days, on receivable, payable, and bank accounts.

**Theorem `matching_number_iff_graph`.** `matching_number` is empty exactly when the line has no partial and no full reconcile. If it is non-empty, it equals either the live full-reconcile id or `'P'` plus the component number of a live partial. A deleted full reconcile cannot be displayed.

### F3. Exchange line steals the bank-match link

[odoo/odoo#207968](https://github.com/odoo/odoo/pull/207968). Two rates, invoice on one date, payment on the other. The exchange line is included in `reconciled_lines_ids`. The widget no longer resolves a single move and shows the statement instead.

**Theorem `exchange_move_is_not_a_document_link`.** The user-facing link of a reconciliation is the invoice or the payment, never the exchange move. The exchange move is a child of the partial and is reversed with it.

### F4. Unrealized FX and valuation FX posted on the wrong account, or too early

[#195073](https://github.com/odoo/odoo/pull/195073) and [#206095](https://github.com/odoo/odoo/pull/206095). Draft valuation corrections are ignored, so an exchange entry appears. Or the difference is posted to the generic exchange account instead of stock valuation.

**Theorem `fx_waits_for_draft_valuation`.** If a draft valuation move is linked to the same receipt, no exchange move is posted. When an exchange move is posted, its account is the one the valuation policy names (stock valuation for real-time stock, otherwise the company exchange gain/loss). The move balances. Reversing the partial reverses it.

**Theorem `unrealized_fx_is_a_dated_reversal_pair`.** A period-end unrealized revaluation is a balanced move dated on the close date plus a reversing move dated the next day. It does not change `amount_currency` on the open invoice. Sum of the pair is zero.

### F5. Cent drift on e-invoice import and export

[Odoo forum 295925](https://www.odoo.com/forum/help-1/peppol-import-ignores-lineextensionamount-causing-rounding-discrepancies-version-190-295925), Odoo 19. A Peppol bill with 21 lines carries `LineExtensionAmount` 10.98 and a six-decimal price 0.136986 times quantity 80.12. Odoo recomputes the line and shows 11.22. The XML total is 61.12 and the Odoo total is 59.79. Separately, cash rounding on a POS invoice is not written to BT-114, so BR-CO-16 fails (forum thread on Odoo 17, same identity). Zero-rated invoices fail Schematron until the tax category is `Z` rather than a vague 0% description. ([Forum 293810](https://www.odoo.com/forum/help-1/peppol-error-when-sending-an-invoice-without-a-vat-amount-293810)).

**Theorem `en16931_identities`.** For every issued invoice, in minor units:

```
sum(line_net) = tax_exclusive
tax_exclusive + tax_total = tax_inclusive
tax_inclusive − prepaid + rounding = payable
```

and each `line_net` equals the rounded product of quantity and unrounded unit price, plus charges, minus allowances. Import stores the XML `LineExtensionAmount` as the line amount. A recomputation that disagrees by one minor unit is a validation error, not a silent overwrite.

**Theorem `rounding_amount_is_a_line`.** A cash-rounding difference is a posted line and is emitted as BT-114. It is not left only on the payment.

### F6. Lock date bypassed by postponement, by exception, or by a child company

The postpone rule is documented, not a bug, and it is still a bypass of the date the user entered. Exceptions are documented and audited. A hard lock has no exception in the public model. Parent hard locks propagate down. Soft locks do not, in the function that was read. A third-party module advertises a group that moves the hard lock backward. That is an ecosystem bypass of the inalterability Odoo itself documents.

**Theorem `hard_lock_monotonic`.** `hard_lock_date` only moves forward. No role, including administrator, writes an earlier date or null. Exceptions do not mention `hard_lock_date`.

**Theorem `locked_date_is_rejected`.** If `violated(date, journal, has_tax)`, `post_move` returns the lock field and the date. The stored accounting date is unchanged.

**Theorem `tax_lock_sees_tax`.** Any move with a tax line is checked against `tax_lock_date`, whatever the journal type.

### F7. Peppol registration and empty elements

Community databases have been refused by Odoo's Peppol proxy with `db_invalid` even when a company is active. A public forum thread in November 2026 records Odoo staff calling that a server-side subscription check that they intended to remove after KYC. ([Forum, Odoo 19 Community Peppol](https://www.odoo.com/forum/help-1/odoo-19-community-peppol-registration-blocked-by-db-invalid-true-despite-an-existing-active-company-398934)). KoSIT 2.6.0 also notes that an empty Purchase Order reference used to fail PEPPOL-EN16931-R008 when a sales-order reference required the element to exist.

**Theorem `no_empty_einvoice_nodes`.** Optional elements are omitted. Required elements are non-empty. The CustomizationID is one of the CIUS identifiers the company is configured to send. A failed Schematron check refuses Send. The invoice stays posted. It is not marked sent.

Statera should not depend on `peppol.api.odoo.com` for the right to emit XML. Transmission is a connector. Validation is local.

### F8. Provider payments forced through a partial

[odoo/odoo#266662](https://github.com/odoo/odoo/pull/266662). Payments that arrive from a payment provider were allowed to partial-reconcile. The fix says they are fully paid or not paid. A half match leaves a residual that no bank line will ever close, because the provider already captured the full amount.

**Theorem `provider_payment_is_atomic`.** A payment whose origin is an external capture either matches the full captured amount or stays unmatched. It does not create a partial for a smaller invoice unless the remainder is an explicit write-off in the same transaction.

### F9. Statement residual stored as a float

`amount_residual` on the statement line is a float in Community 19.0. Reconciliation models compare it to floats. That is the rounding-drift class underneath F5, inside the bank screen rather than the invoice.

**Theorem `residual_is_minor_units`.** Every residual, partial amount, and board line is an integer of minor units. The sum of partials on a line equals the line amount minus the open residual. No float crosses the post boundary.

### F10. Grouped deferral double-counts if the reversal is dropped

The grouped deferral example recognizes a cumulative total and reverses it the next day. Dropping the reversal, or running it in a locked next day, counts the same revenue in two months.

**Theorem `deferral_partition`.** For delta recognition, the sum of recognition moves equals the deferred amount, each move is balanced, and no two moves recognize the same day. For grouped compatibility mode, each cumulative entry has a reversal dated the next day, the pair sums to zero, and December does not post a further entry when the period has already been fully recognized.

### Candidate Lean theorems, in the order to prove them

These extend `proof/Ledger.lean`. They do not replace it.

| Id | Statement |
|---|---|
| `residual_is_minor_units` | Partials, residuals, board lines, deferral shares are `Nat` minor units |
| `partial_amounts_bounded` | `amount`, `debit_amount_currency`, `credit_amount_currency` are positive and at most the open amount of each side |
| `full_reconcile_iff_zero` | A full reconcile exists iff every linked line has zero residual in company currency and in document currency |
| `matching_number_iff_graph` | The displayed match id is empty iff no live partial and no live full reconcile |
| `unreconcile_is_local` | Deleting one partial does not delete another and does not rewrite an unrelated statement line |
| `suspense_iff_open` | A statement line is reconciled iff its suspense residual is zero and its liquidity line still exists |
| `exchange_move_is_not_a_document_link` | The exchange move is a child of the partial, balanced, and reversed with the partial |
| `fx_pair_sums_to_zero` | An unrealized revaluation and its next-day reversal sum to zero and do not edit the open invoice |
| `caba_tax_conserved` | Sum of cash-basis tax on an invoice's partials equals the invoice tax, and no partial takes more than the remainder |
| `locked_date_is_rejected` | Inclusive violation refuses the post and names the lock |
| `hard_lock_monotonic` | Hard lock only moves forward and has no exception |
| `depreciation_board_exact` | Sum of board lines equals depreciable base. Declining lines are positive, monotone, and never exceed the residual. Remainder sits on the last line |
| `deferral_partition` | Recognition shares sum to the source amount and do not overlap in days |
| `en16931_identities` | BR-CO-10, BR-CO-15, BR-CO-16 hold before XML is emitted |
| `bank_line_idempotent` | One external id (`AcctSvcrRef` or provider id) creates one statement line |
| `bank_account_only_from_statement` | A posted line on a bank or cash account is the liquidity line of a statement line (the Odoo 20 rule, as a Statera choice) |
| `report_prefix_agrees_with_lines` | The prefix engine's example (`21D` → 25) holds, and the sum of a closed report's balance-sheet lines plus the earnings plug is zero |

## 9. Rust shapes and the SQLite WAL schema

These tables extend the existing single-writer WAL database in `crates/statera-store/src/db.rs`. They do not open a second ledger. Posted money still lands in `journal_moves` and `journal_lines`, which `proof/Ledger.lean` already constrains.

The current `accounts` primary key is `(company_id, code INTEGER)`. Odoo 20 makes the code optional and replaces groups with a parent account. New accounts use a surrogate id. `code` becomes a nullable unique business key. Existing rows keep their code as the id until a migration is written. That migration is not part of this document's code change.

```sql
-- Surrogate chart. code is the SKR number when the pack has one.
CREATE TABLE account_node (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL REFERENCES companies(id),
    parent_id     INTEGER REFERENCES account_node(id),
    code          TEXT,                       -- optional after the Odoo 20 rule
    name          TEXT NOT NULL,
    kind          TEXT NOT NULL,              -- asset_cash, asset_receivable, income, ...
    reconcile     INTEGER NOT NULL DEFAULT 0, -- payment-reconciliation suggestion
    currency      TEXT,                       -- forced currency, else NULL
    UNIQUE (company_id, code)
);

-- Five locks. hard_lock has no exception table.
CREATE TABLE company_lock (
    company_id            INTEGER PRIMARY KEY REFERENCES companies(id),
    sale_lock             TEXT,   -- ISO date, inclusive
    purchase_lock         TEXT,
    tax_lock              TEXT,
    fiscal_lock           TEXT,
    hard_lock             TEXT
);

CREATE TABLE lock_exception (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL REFERENCES companies(id),
    user_id       INTEGER,                  -- NULL = everyone
    field         TEXT NOT NULL CHECK (field IN
                    ('sale_lock','purchase_lock','tax_lock','fiscal_lock')),
    lock_date     TEXT NOT NULL,
    reason        TEXT NOT NULL,
    ends_at       TEXT,                     -- NULL = until revoked
    state         TEXT NOT NULL CHECK (state IN ('active','revoked','expired'))
);

-- One external bank transaction. Idempotent on external_id.
CREATE TABLE bank_line (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL,
    journal_id      INTEGER NOT NULL,
    external_id     TEXT NOT NULL,
    booked_on       TEXT NOT NULL,
    amount_minor    INTEGER NOT NULL,       -- signed, statement direction
    currency        TEXT NOT NULL,
    amount_currency INTEGER,
    partner_id      INTEGER,
    label           TEXT NOT NULL,
    state           TEXT NOT NULL CHECK (state IN ('imported','partial','reconciled')),
    move_id         INTEGER REFERENCES journal_moves(id),
    UNIQUE (company_id, external_id)
);

CREATE TABLE partial_reconcile (
    id                     INTEGER PRIMARY KEY,
    company_id             INTEGER NOT NULL,
    debit_line_id          INTEGER NOT NULL REFERENCES journal_lines(id),
    credit_line_id         INTEGER NOT NULL REFERENCES journal_lines(id),
    amount_minor           INTEGER NOT NULL CHECK (amount_minor > 0),
    debit_currency_minor   INTEGER NOT NULL CHECK (debit_currency_minor > 0),
    credit_currency_minor  INTEGER NOT NULL CHECK (credit_currency_minor > 0),
    full_id                INTEGER,
    exchange_move_id       INTEGER REFERENCES journal_moves(id),
    max_date               TEXT NOT NULL
);

CREATE TABLE full_reconcile (
    id          INTEGER PRIMARY KEY,
    company_id  INTEGER NOT NULL
);

-- match_label is derived, never written by hand:
-- full id text, or 'P' || component, or NULL.
-- A check constraint cannot see the graph. verify_all() recomputes it.

CREATE TABLE reconcile_model (
    id          INTEGER PRIMARY KEY,
    company_id  INTEGER NOT NULL,
    name        TEXT NOT NULL,
    sequence    INTEGER NOT NULL,
    trigger     TEXT NOT NULL CHECK (trigger IN ('manual','auto')),
    amount_min  INTEGER,
    amount_max  INTEGER,
    label_op    TEXT CHECK (label_op IN ('contains','not_contains','regex')),
    label_param TEXT
);

CREATE TABLE reconcile_model_line (
    id           INTEGER PRIMARY KEY,
    model_id     INTEGER NOT NULL REFERENCES reconcile_model(id),
    sequence     INTEGER NOT NULL,
    account_id   INTEGER,
    partner_id   INTEGER,
    amount_type  TEXT NOT NULL CHECK (amount_type IN
                   ('fixed','percentage_balance','percentage_line','regex')),
    amount_minor INTEGER,
    CHECK (account_id IS NOT NULL OR partner_id IS NOT NULL)
);

CREATE TABLE asset (
    id                    INTEGER PRIMARY KEY,
    company_id            INTEGER NOT NULL,
    name                  TEXT NOT NULL,
    method                TEXT NOT NULL CHECK (method IN
                            ('straight','declining','declining_then_straight')),
    computation           TEXT NOT NULL CHECK (computation IN
                            ('no_prorata','constant_periods','days_per_period')),
    original_minor        INTEGER NOT NULL CHECK (original_minor >= 0),
    salvage_minor         INTEGER NOT NULL CHECK (salvage_minor >= 0),
    factor_ppm            INTEGER,          -- declining factor in parts per million, annual
    start_on              TEXT NOT NULL,
    duration_months       INTEGER NOT NULL CHECK (duration_months > 0),
    state                 TEXT NOT NULL CHECK (state IN
                            ('draft','running','paused','closed')),
    asset_account_id      INTEGER NOT NULL,
    accum_account_id      INTEGER NOT NULL,
    expense_account_id    INTEGER NOT NULL,
    CHECK (salvage_minor <= original_minor)
);

CREATE TABLE asset_board_line (
    id            INTEGER PRIMARY KEY,
    asset_id      INTEGER NOT NULL REFERENCES asset(id),
    seq           INTEGER NOT NULL,
    on_date       TEXT NOT NULL,
    amount_minor  INTEGER NOT NULL CHECK (amount_minor >= 0),
    move_id       INTEGER REFERENCES journal_moves(id),
    UNIQUE (asset_id, seq)
);

CREATE TABLE deferral (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL,
    source_move_id  INTEGER NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('revenue','expense')),
    basis           TEXT NOT NULL CHECK (basis IN ('days','months','full_months')),
    mode            TEXT NOT NULL CHECK (mode IN ('delta','grouped_reversal')),
    amount_minor    INTEGER NOT NULL CHECK (amount_minor > 0),
    start_on        TEXT NOT NULL,
    end_on          TEXT NOT NULL
);

CREATE TABLE einvoice_out (
    id               INTEGER PRIMARY KEY,
    move_id          INTEGER NOT NULL REFERENCES journal_moves(id),
    profile          TEXT NOT NULL,         -- xrechnung-cius, peppol-bis-3
    customization_id TEXT NOT NULL,
    xml_sha256       TEXT NOT NULL,
    schematron_ok    INTEGER NOT NULL CHECK (schematron_ok IN (0,1)),
    sent_at          TEXT
);
```

WAL pragmas stay as they are: one writer, `foreign_keys = ON`, and `BEGIN IMMEDIATE` around any transaction that posts a move and a partial together. `verify_all()` grows the checks in §8. A failure is a row in the verification report, not a swallowed `rusqlite` error.

Rust types mirror the tables and do not grow a second amount type. `MinorUnits` stays `u64` on the line (Statera stores debit and credit unsigned) and signed residuals live in `i64` only at the match layer, converted at the boundary with the existing `to_i64` / `to_u64` guards.

Bank secrets, Ponto tokens, and ELSTER certificates do not get columns. They stay in the connector vault. The ledger stores the external id and the posted move.

Report expressions are not SQL. A prefix expression, a tag difference, and an aggregate are a small enum evaluated in Rust over a snapshot of posted lines. Custom Python is out of the kernel.

## 10. Requirements, alternatives, risks, tests

### Functional acceptance

- **FR-1 Lock tuple.** Given the five dates, a sale move, a purchase move, a general move with tax, and a general move without tax, each is accepted or rejected exactly by the predicate in §4.3. The accounting date in the rejected attempt is unchanged.
- **FR-2 Hard lock.** An attempt to move `hard_lock` backward, or to insert a `lock_exception` for it, fails. A parent hard lock rejects a child post on or before that date.
- **FR-3 Statement.** Importing the same CAMT `AcctSvcrRef` twice yields one `bank_line`. Matching part of it creates one partial. Unmatching that partial leaves every other partial in the database.
- **FR-4 Full reconcile.** A full row exists only when every linked residual is zero. Deleting it clears `matching_number` on its lines in the same transaction.
- **FR-5 Cash basis.** Two partials of 40% and 60% of a taxed invoice recognize 40% and 60% of the tax, in minor units, summing to the invoice tax.
- **FR-6 Asset.** A straight-line board of `n` lines sums to `original − salvage`. A declining board is monotone and ends at zero residual above salvage. Disposal posts a balanced move and closes the asset. No further board line posts.
- **FR-7 Deferral.** Days basis, inclusive, sums to the source amount. Grouped mode either is not implemented, or every cumulative entry has a next-day reversal.
- **FR-8 E-invoice.** An invoice that breaks BR-CO-10, BR-CO-15, or BR-CO-16 does not get `schematron_ok = 1` and does not get `sent_at`.
- **FR-9 Bank origin.** With the Odoo 20 rule enabled, posting a miscellaneous move directly to a bank account is rejected. The liquidity line of a statement is the allowed path.
- **FR-10 Report.** The published prefix example (`21D` matches only the debit-balance account) holds on a fixture.

### Non-functional

No latency target is stated. None was measured. The constraints that are real:

- Amounts are integers. A float column in a money table is a failed review.
- One SQLite writer. A second connection that writes money is a failed review.
- Every rejected post names the rule (`hard_lock`, `br-co-16`, `partial_bound`, …) in the error the caller logs. No empty `catch`.
- Bank credentials and certificates are not in this database.
- Posted rows are append-only. Correction is a reversal move. That is the existing GoBD theorem.
- Retention of the chain is the operator's backup duty. The Germany guide's ten-year remark is the taxpayer's obligation, not a timer inside the database.

### Alternatives

| Approach | Why it was not the core |
|---|---|
| Vendor Odoo Community `account` | LGPL, and the project rule on `german.rs` is zero LGPL inside the crate. Reading it to write this spec is allowed. Linking it is not the architecture. |
| OCA `account_reconcile_oca`, `account_asset_management`, `mis_builder` | AGPL, and the 2026-12-06 note found several `20.0` trees empty. Useful as a behavioral oracle later. Not the kernel. |
| Reimplement Ponto, Salt Edge, Syncfy, FinTS inside the ledger | Those are consent and transport. A connector emits `bank_line` rows. |
| Copy Odoo's "postpone the date" lock | It hides a closed period. Rejection is already proved and is the stricter GoBD behavior. |
| One boolean `locked_periods` row | Cannot express sales locked while purchases are open, or a filed tax return. The five-date tuple replaces it for accounting closes. The old table can stay until the tuple is enforced. |

### Risks

| Risk | What would show it | Mitigation |
|---|---|---|
| Declining factor applied twelve times | A 5-year asset at 20% loses more than the base in year one | `factor_ppm` is annual. The board test sums to the base |
| Grouped deferral copied badly | Revenue doubled in the month after a reversal is skipped | Default to delta mode |
| Optional account codes | Two SKR lines collapse onto one primary key | Surrogate `account_node.id` |
| Parent-account reports | A code prefix still used after codes become optional | Reports gain an explicit account-set, prefix is only a pack convenience |
| PISP marked reconciled early | A bill shows reconciled before the statement arrives | `paid` and `reconciled` stay distinct |
| Schematron version drift | KoSIT 2.6.0 already raised BR-TMP-2 to fatal | Pin the Schematron version in `einvoice_out.profile` |
| Reading OEL later "to fill UNPUBLISHED" | A formula appears without a public URL | The gap stays a gap until Odoo documents it |

### Tests that prove the slice

- Unit: the predicate in §4.3, the three depreciation readings, the inclusive day split, the EN 16931 identities, the partial bound.
- Property: random partial graphs. Delete a random edge. Assert the other edges and their statement counterparts are unchanged.
- Fixture: the cash-basis 1,150 example. The CABA move balances and the tax report sees 150 only after reconciliation.
- Fixture: the grouped deferral January and February numbers from the guide (2,400 cancel, 150 then 300 recognized).
- Fixture: CAMT file imported twice. One `bank_line`.
- Negative: post on the hard-lock date. Error names `hard_lock`. The move is still draft and still dated that day.
- E-invoice: the six-decimal price case from forum 295925. The stored line net is the XML line amount, and the identities hold.
- `verify_all()` fails when a `matching_number` has no live partial. That is the consume-side check for F2.

No week plan. The work lands in the existing store and the existing proofs, after `closed_period_cannot_post` grows the five-date predicate.

## 11. Source register

URLs that were fetched or whose returned page text was read in this pass.

Odoo documentation and notes:

- https://www.odoo.com/odoo-20-release-notes
- https://www.odoo.com/odoo-19-release-notes
- https://www.odoo.com/odoo-18-release-notes
- https://www.odoo.com/blog/odoo-news-5/meet-odoo-20-2439
- https://www.odoo.com/blog/business-hacks-1/how-to-manage-current-years-earnings-in-odoo-19-compared-to-previous-versions-2107
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/year_end.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/customize.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/reconciliation.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/reconciliation_models.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/bank/bank_synchronization.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/vendor_bills/assets.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/vendor_bills/deferred_expenses.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/customer_invoices/deferred_revenues.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/customer_invoices/electronic_invoicing.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/taxes/cash_basis.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/get_started/multi_currency.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/get_started/consolidation.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/reporting/intrastat.html
- https://www.odoo.com/documentation/19.0/applications/finance/accounting/payments/batch_sdd.html
- https://www.odoo.com/documentation/19.0/de/applications/finance/accounting/payments/pay_sepa.html
- https://www.odoo.com/documentation/19.0/nl/applications/finance/accounting/customer_invoices/epc_qr_code.html
- https://www.odoo.com/documentation/19.0/applications/finance/fiscal_localizations/germany.html
- https://www.odoo.com/documentation/saas-17.4/applications/finance/accounting/reporting/data_inalterability.html

Public LGPL source (read, not vendored):

- https://github.com/odoo/odoo/blob/19.0/addons/account/models/company.py
- https://github.com/odoo/odoo/blob/20.0/addons/account/models/company.py
- https://github.com/odoo/odoo/blob/19.0/addons/account/models/account_lock_exception.py
- https://github.com/odoo/odoo/blob/19.0/addons/account/models/account_partial_reconcile.py
- https://github.com/odoo/odoo/blob/19.0/addons/account/models/account_full_reconcile.py
- https://github.com/odoo/odoo/blob/19.0/addons/account/models/account_reconcile_model.py
- https://github.com/odoo/odoo/blob/19.0/addons/account/models/account_bank_statement_line.py
- https://github.com/odoo/odoo/blob/20.0/addons/account/models/account_payment.py

Practitioner reports and standards:

- https://github.com/odoo/odoo/issues/279278
- https://github.com/odoo/odoo/pull/266543
- https://github.com/odoo/odoo/pull/207968
- https://github.com/odoo/odoo/pull/195073
- https://github.com/odoo/odoo/pull/206095
- https://github.com/odoo/odoo/pull/266662
- https://github.com/odoo/odoo/pull/121864
- https://github.com/itplr-kosit/xrechnung-schematron/releases
- https://docs.peppol.eu/poacc/billing/3.0/bis/#_rounding
- https://www.odoo.com/forum/help-1/peppol-import-ignores-lineextensionamount-causing-rounding-discrepancies-version-190-295925
- https://www.odoo.com/forum/help-1/peppol-error-when-sending-an-invoice-without-a-vat-amount-293810
- https://www.odoo.com/forum/help-1/odoo-18-lock-dates-frequently-asked-questions-263564
- https://www.odoo.com/forum/help-1/odoo-19-community-peppol-registration-blocked-by-db-invalid-true-despite-an-existing-active-company-398934
- https://muchconsulting.com/blog/odoo-2/odoo-20-purchase-to-pay-199

Proxy named by the bank-sync guide: https://production.odoofin.com/

Count of distinct URLs in this register: 46. The consolidation, Intrastat, deferred-expense, SEPA, and e-invoice pages were read through Odoo's localized HTML, which embeds the English sentences cited above. The English path is the citation.

## 12. What this pass did not verify

- The DATEV EXTF column contract (header version, 125 fields, Windows-1252). Not on the Odoo Germany page.
- The numeric declining-balance prorate, and asset day-count.
- Intercompany elimination journal lines.
- The Odoo 20 matching-rule tolerance algorithm.
- Whether Odoo emits ZUGFeRD 2.3 or XRechnung 3.0.2 specifically.
- A Germany section of the Odoo 20 release notes. The fetched page has no such section.
- OSS as an Odoo screen.
- Any OEL source file.
- Any Sodi or SSTN server.
