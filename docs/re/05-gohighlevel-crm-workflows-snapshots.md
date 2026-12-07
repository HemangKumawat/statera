# Slice S6 clean-room specification: GoHighLevel CRM, workflows, snapshots

**Status:** Proposed. Clean-room. No GoHighLevel or LeadConnector source was opened. No private HighLevel account was signed into. No customer export was read.
**Created:** 2026-12-07
**Baseline:** HighLevel public API pages on `marketplace.gohighlevel.com` that answered on 2026-12-07 (resource pages marked Version `v3`, plus the Private Integration page that still shows `Version: 2021-07-28`). Help-center articles on `help.gohighlevel.com` with the modified dates cited below. Official plan pages on `gohighlevel.com`. One public Reddit thread. One public ideas-board request.
**Statera anchors already proved:** `proof/AgentGate.lean`, `proof/Idempotency.lean`, `proof/SubscriptionsAndRental.lean` (half-open `[startMs, endMs)`), `proof/SecurityPqc.lean` (`ML-DSA-65` audit chain), `crates/statera-core/src/connectors.rs` (`statera.thread/1`). Slice S6 is the growth pillar. This file specifies it. It does not implement it.

HighLevel, GoHighLevel, and LeadConnector are the same vendor in the public docs. The API host is `https://services.leadconnectorhq.com`. The product UI still says HighLevel. This spec uses HighLevel for the product and the path names the docs use.

## What the public record does not support

These are specification inputs, not footnotes. A Statera rule below is ours. It is not a claim that HighLevel already does it.

1. **Snapshots are not a published JSON or TOML file.** The help center describes an agency-side copy of selected configuration assets from one sub-account into another. You build a sub-account, then capture it. Load can override or skip a conflicting asset. Nothing in the pages read is a portable document with a schema, a signature, or a version integer. A public ideas post still asks for `POST /v1/locations/{locationId}/snapshots/load`. The v3 workflow and contact indexes read here do not list a snapshot-load route. Statera’s signed TOML snapshot is a replacement we define. It is not a reconstruction of a HighLevel file format. Source: [Snapshots overview](https://help.gohighlevel.com/support/solutions/articles/48000982511-snapshots-overview) (modified 9 Oct 2026), [ideas post](https://ideas.gohighlevel.com/ad-reporting-and-attribution/p/api-endpoint-to-load-a-snapshot-onto-a-sub-account-enable-trigger-link-workflow).

2. **`monetaryValue` is a JSON number, not integer minor units.** Create Opportunity takes `monetaryValue` with `>= 0` and example `220`. The create body has **no currency field**. The OpportunityCreate webhook example is `"monetaryValue": 40` with `"type": "number"`. A float copied into a journal line is forbidden here. An importer may draft a quote only after a location currency is read from a field this session did not verify. If that currency is absent, the raw decimal is stored and no commercial document is posted. Source: [Create Opportunity](https://marketplace.gohighlevel.com/docs/ghl/opportunities/create-opportunity), [OpportunityCreate](https://marketplace.gohighlevel.com/docs/webhook/OpportunityCreate).

3. **The workflow definition API is not generally available.** Create, get-definition, update, delete, logs, and step-types return `403` with `WORKFLOW_API_NOT_ENABLED_FOR_LOCATION` unless that sub-account or its agency is on the allow-list. The docs say this is not a token or scope failure. A migration must not assume it can export every client’s DAG. The builder UI remains the source of what most accounts can do. The v3 definition shape below is the contract for accounts that are allowed. Source: [Workflows API v3](https://marketplace.gohighlevel.com/docs/ghl/workflows/workflows), [create-workflow compact spec](https://marketplace.gohighlevel.com/docs/llms/v3/workflows.md).

4. **There is not one `Version` header.** Current contact, opportunity, calendar, and workflow pages say send `v3`. The Private Integration page’s own curl examples still send `Version: 2021-07-28` to `POST /contacts/` and `GET /locations/{id}`. Lookup-by-email says versions before `v3` return 400. A client pins the version the endpoint page requires. Source: [Private Integrations](https://marketplace.gohighlevel.com/docs/Authorization/PrivateIntegrationsToken), [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

5. **DND key casing is not stable across surfaces.** The ContactDndUpdate example uses `SMS`, `Email`, `Call`, `GMB`, `FB`. Update Contact v3 says the keys are `call`, `email`, `sms`, `whatsApp`, `gmb`, `fb`, and that capitalised keys such as `Email` are rejected with 422. An importer that replays a webhook body into Update Contact will 422. Source: [ContactDndUpdate](https://marketplace.gohighlevel.com/docs/webhook/ContactDndUpdate), [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

6. **Create Contact has no idempotency key, and Update ignores `If-Match`.** The create page says: “`Idempotency-Key` is not supported. Retrying a request that timed out can create a duplicate contact.” Update says `If-Match` is ignored and the response `ETag` must not be used for concurrency control. Source: [Create Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/create-contact), [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

7. **“Won” does not create a quote, order, invoice, or reservation.** Opportunity status is `open | won | lost | abandoned`. Invoices are a separate webhook family (`InvoicePaid` is listed; its body was not fetched for this spec). One-click conversion is a Statera command. It is not a HighLevel transition. Source: [Create Opportunity](https://marketplace.gohighlevel.com/docs/ghl/opportunities/create-opportunity), [webhook index](https://marketplace.gohighlevel.com/docs/llms.txt).

8. **GDPR in the help center is a tag and a custom field.** The consent article tells the user to store legal basis as a contact custom field and a tag (`Consent`, `Contractual Obligation`, `Legitimate Interest`) and to put a checkbox on a form. It does not define an immutable proof (text hash, timestamp, channel, source id). Update Contact **replaces the whole tag list** when `tags` is sent. A later automation can wipe the basis. Source: [legal basis](https://help.gohighlevel.com/support/solutions/articles/155000006325-how-to-get-customer-consent-or-track-legal-basis-to-process-your-lead-s-or-customer-s-personal-data), [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

9. **The messaging policy that was read is a US carrier / TCPA policy, not DSGVO.** It requires opt-in, “Reply STOP to unsubscribe”, and treats STOP as permanent DND. It also says one-to-one conversation, test SMS, resend, and MissedCallTextBack stay allowed when the account is suspended. That exception is not copied. Source: [LC Phone messaging policy](https://help.gohighlevel.com/support/solutions/articles/48001213941-messaging-policy).

10. **Plan marketing pages disagree with each other.** Monthly prices `$97 / $297 / $497` appear on the official pricing page and on several official offer pages. The pricing FAQ read here says Starter includes **3** sub-accounts. An older official “how much does it cost” page says Starter has **2** sub-accounts. One pricing-card scrape placed `$2970 /Year` next to the `$497` Founder card, which does not match `$497 × 10`. Yearly price and the Starter sub-account cap are **not** requirements. Usage rates (SMS, email, AI) were not taken from a vendor rate card in this session and are not specified. Source: [pricing](https://www.gohighlevel.com/pricing), [how much does it cost](https://www.gohighlevel.com/how-much-does-go-high-level-cost).

11. **Refresh-token lifetime is not on the token page that was read.** `expires_in` examples are `86399` and `86400` (seconds) for the access token. The refresh token is returned. Practitioner blogs say it lasts about a year. That sentence is not in the Get Access Token page, so it is not a requirement. Source: [Get Access Token](https://marketplace.gohighlevel.com/docs/ghl/oauth/get-access-token).

12. **Trigger type keys are not a closed list.** Create Workflow’s example trigger type is the string `contact_created`. The docs say the real field schema comes from `GET /workflows/step-types`, which is allow-listed, paged, and matched by substring on the key. Help-center trigger **names** below are UI names. They are not asserted to be the `type` strings.

13. **`utmTerm` and `utmCampaign` are not fields on the contact attribution object that was read.** The object has `campaign` (name), `utmSource`, `utmMedium`, `utmContent`, click ids, and a Microsoft click id spelled `msclikid` (not `msclkid`). An importer that expects the usual five UTM keys will drop data or invent keys. Source: [Update Contact response](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

14. **Contact responses can still carry `ssn`, and `gender` until v4.** Neither belongs in Statera. The import drops both. `gender` is deprecated from v4 and should already live in a custom field if a business needs it. Source: [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

15. **A workflow `version` is not a format version and is not always an integer.** The docs say delete-and-restore adds `0.1`, and a stale version on update is `422`. Statera snapshot and workflow versions are integers. We do not copy the fractional counter.

16. **`triggerRelation` is ignored on write.** The API accepts `and | or` and then always stores `or`. Multiple triggers are a disjunction. A snapshot that needs AND must encode it as a condition step, not as that field.

17. **X search on 2026-12-07 did not return a technical failure report worth citing.** The posts that matched were product marketing. Failure modes in section 3 are grounded in the help center, the API’s own warnings, and one Reddit thread. Where a blog is the only teller, the spec says so and does not promote the blog to a vendor contract.

## Problem

Agencies pay HighLevel so one sub-account can hold the lead, the pipeline, the inbox, the booking link, the form, the review ask, and the automation that ties them together. The moat is not the page builder. The moat is that a missed call, a form, a tag, a stage change, and a paid invoice are the same contact, and a workflow can act on that contact without a Zapier account.

Statera already has the pieces HighLevel keeps reimplementing without a proof: a company wall, integer money, an idempotent thread ingest, an agent ceiling, and a half-open reservation interval. Slice S6 adds the growth objects on that kernel. It does not add a funnel renderer, an SMS carrier, a bulk mail transfer agent, or a second ledger.

## Success metrics

| Gate | Target | How it is measured |
|---|---|---|
| No new `sorry` | `proof/check.sh` still reports zero `sorryAx` after `GrowthAndWorkflows.lean` lands | Lean build |
| Company wall | A workflow enrollment, send, or snapshot apply whose `company_id` is outside the actor’s companies does not commit | Existing `cross_company_agent_denied`, plus a store test |
| DND | A send on a channel whose row is `active` or `permanent`, or whose global `dnd` is set, inserts no outbound message | Store test, one channel at a time |
| Send once | The same `(company, enrollment, step, idempotency_key)` inserts one outbound row | Run the step twice |
| No float money | A HighLevel `monetaryValue` of `10.5` with unknown currency does not create a journal line | Import test |
| Overlap | Two confirmed bookings of one resource with overlapping `[start_ms, end_ms)` cannot both commit; touching endpoints can | Existing `overlapping_reservation_rejected` and `endpoint_touch_allowed` |
| Snapshot | Applying a snapshot does not delete a contact, a thread event, or a posted move | Store test |
| Replay | The same inbound webhook id does not append a second audit link or a second send | Existing `thread_events.event_id` primary key |

No latency target is stated. None was measured. The doctrine’s “~20 MB” binary and this slice’s “do not grow a funnel builder” are design constraints, not a measured size.

---

## 1. What agencies pay for

### 1.1 Agency, sub-account, and snapshots

The commercial unit is the **agency**. The data unit is the **location** (`locationId`), which the UI calls a sub-account. OAuth tokens say which level they are: `userType` `Company` or `Location`, with `companyId` on the agency and `locationId` only on a sub-account token. An agency token with `oauth.write` can mint a location token at `POST /oauth/locationToken`. That route’s auth method, on the page read, is OAuth, not a Private Integration Token. Source: [Get Access Token](https://marketplace.gohighlevel.com/docs/ghl/oauth/get-access-token), [location token](https://marketplace.gohighlevel.com/docs/ghl/oauth/get-location-access-token).

Most CRM routes want a **sub-account** bearer token. `locationId` in the body or query must be that token’s location. A mismatch is a `403`. Statera’s `company_id` is this boundary. One Statera company is one location. An agency that runs many clients has many companies in one SQLite file (or one file per client). There is no second tenant id hiding inside the row.

**What the monthly fee is, as far as the official pages agree.**

| Plan, as named on official pages | Monthly price seen on those pages | What the pages attach to it |
|---|---|---|
| Starter | $97 | Core CRM, funnels, calendars, workflows, email and SMS. Sub-account cap is stated as 3 on the pricing FAQ and as 2 on an older official page. Not copied. |
| Unlimited | $297 | Unlimited sub-accounts. Offer pages add basic API access and phone/email rebilling without markup. |
| Agency Pro, also shown as Founder and as SaaS Pro | $497 | SaaS mode (resell under the agency’s brand, automated sub-account creation). Offer pages add rebilling **with markup** and advanced API access. |

Sources: [pricing](https://www.gohighlevel.com/pricing), [offer page still naming Agency Pro](https://www.gohighlevel.com/dom-bavaro-497?fp_ref=dom-bavaro17), [how much](https://www.gohighlevel.com/how-much-does-go-high-level-cost). Trial length on those pages is 14 days in some and 30 days in others. Trial length is not a requirement.

Contacts and users are advertised as unlimited on the plan pages read. The thing that is not unlimited is usage: phone, SMS, email, and AI sit on top of the plan, and the $497 tier is the one described as allowing the agency to mark that usage up. That markup, plus the workflow that can send without a proved cap, is the lock-in. Statera does not resell a carrier. Transport is an adapter. The ledger records cost only when the adapter reports an integer minor amount.

**Snapshots.** A snapshot is a named selection of configuration from one source sub-account. The overview (9 Oct 2026) says you do not build the snapshot from scratch. You configure the source, then **Create**. You can select all assets or pick items. Actions the same page names: Create, Load into an existing sub-account, create a new sub-account from a snapshot, Share, Import into the agency library, Refresh from the source, Push to linked sub-accounts, View, Manage linked assets. Refresh is manual. The source does not push itself.

The load FAQ on that page: choose assets, review conflicts, override or skip. Loading is not supposed to delete contacts. Existing data changes only when the operator overrides a conflicting **asset**.

**Copied, as far as the overview and the older capture article agree:** workflows, funnels, websites, forms, surveys, calendars, pipelines, tags, folders, email and SMS templates, custom fields, custom values, trigger links, membership products, dashboards, and (with post-load setup) WhatsApp templates, Voice AI agents, WordPress sites, documents, custom objects, blogs. Company smart lists and custom-object smart lists can be included. They copy the **filter**, not the rows. The list re-evaluates on the destination’s own records. Source: [overview](https://help.gohighlevel.com/support/solutions/articles/48000982511-snapshots-overview).

**Not copied, from the same overview:** contacts, appointments, conversations, conversation history, messages, reputation data, live activity, Stripe connections, other integrations, assigned Voice AI numbers, LinkedIn lead-gen forms, private dashboards, WordPress plugin or theme licenses, contact-to-contact associations, and assets another creator marked protected. WhatsApp templates still need Meta approval after import. Voice AI still needs a phone number. A domain still needs to be connected. A snapshot is a template, not a backup.

Share-link kinds, from the share article: permanent link, one-time link, email link, agency-restricted (by relationship number), sub-account-restricted, and a marketplace share link. An older note on the same family of articles said custom-**value** values are not copied, only keys. The 9 Oct 2026 overview does not restate that. Statera does not guess. Secrets (API keys, Stripe, SMTP) are never fields in a Statera snapshot. They stay in the operator’s secret store.

Protected assets and “IP protected” snapshots exist as a help article linked from the overview ([Assets Protected Snapshots](https://help.gohighlevel.com/support/solutions/articles/155000002852-assets-protected-snapshots-called-ip-protected-earlier-)). The mechanism is “this asset may not be copied.” Statera’s equivalent is simpler: a snapshot is a signed document the destination chooses to apply. There is no silent push from another company.

**Statera snapshot** (`statera.snapshot/1`) is a TOML document:

- `company_id` of the **source** is recorded and then stripped. Apply always writes the destination `company_id`.
- Assets are pipelines, stages, workflow definitions, forms, calendars, templates, tags, custom-field definitions, and smart-list filters.
- No contact, thread, payment, consent proof, or secret.
- `version` is an integer. Apply of a stale version against a destination asset that has moved is rejected, unless the operator names that asset in an explicit override set.
- Override replaces the asset body and keeps the previous body hash on the `ML-DSA-65` chain. It does not delete rows of other tables.
- The file is signed with the company `ML-DSA-65` key before it leaves the machine. An unsigned file is rejected, same rule as `ExtensionSafety.lean`.

### 1.2 Contacts, smart lists, deduplication, DND, consent, attribution

A contact belongs to one `locationId`. The write response includes `id`, name parts, `email` plus `emailLowerCase`, `phone` stored in **E.164** when the parser can do it, up to 10 `additionalEmails` and 10 `additionalPhones` (`Home | Work | Mobile | Landline`), `tags` (saved lowercase; unknown tags are created), `customFields`, `dnd`, `dndSettings`, `inboundDndSettings`, `type` (`lead` and `customer` are the defaults), `source`, `assignedTo`, `businessId`, `timezone` (IANA), `country` (ISO 3166-1 alpha-2), `dateAdded`, `dateUpdated`, `attributionSource`, `lastAttributionSource`, and a `review` counter object (`reviewEmailSent`, `reviewSmsSent`). Source: [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

**Phone parsing is a migration hazard.** Numbers are stored E.164. A number without a country code is read as a number in the `country` on the request, then the contact’s saved country, then the location’s country, then the agency’s, then **US**. Spaces, dashes, and brackets are stripped. A German mobile sent as `015112345678` from a US-default location becomes a US parse, not `+49…`. Statera rejects any phone that is not already E.164. The import does not guess a country.

**Deduplication is a location setting, not a law.** [Contact duplication preferences](https://help.gohighlevel.com/support/solutions/articles/48001181714) say:

- `Allow Duplicate Contact` **off**: a form or Zapier submission that matches the chosen primary field (and optional secondary) updates the existing contact.
- **On**: a new record is created even when email or phone already exists. The article’s example is the same person in two departments.
- CSV is called out as **not** following that toggle. The same article says CSV duplicates are identified from phone or email, and its FAQ says duplicate contacts cannot be created via CSV upload. Both sentences are on that page. An importer treats CSV and form submissions as different paths and does not assume one switch covers both.
- If the location’s uniqueness check is on, Create and Update return `400` when a primary or additional email or phone already belongs to another contact, and nothing is saved. Source: [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

Lookup is `email` **xor** `phone`, exact, also against additional emails and phones, scoped to the location, page size at most 20, `Version` at least `v3`, empty `contacts` if none. Source: [Contacts](https://marketplace.gohighlevel.com/docs/ghl/contacts/contacts).

Manual merge exists ([merge article](https://help.gohighlevel.com/support/solutions/articles/48001202210-how-to-merge-duplicate-contacts-in-highlevel), modified 23 May 2025). It consolidates records matched on name, email, or phone. The page read does not state a maximum batch size or that the merge is reversible. Practitioner write-ups say the workflow action “Merge Contact” always folds the newer record into the older one, and that goals, wait-for-reply, and trigger links still pointing at the old id break. That action’s official article was not fetched in this session. Statera does not copy “newer dies.” Merge is explicit: the operator or a rule names the surviving `contact_id`. The survivor’s DND becomes the **more restrictive** union (a `permanent` opt-out on either side stays). Consent proofs from both sides are kept. Thread events are re-pointed, not dropped. The losing id remains as an alias so a late webhook still lands once.

**Tags.** On Update, `tags` replaces the full set. `[]` or `null` removes every tag. Omitting the field keeps them. Add and remove go through `POST /contacts/{contactId}/tags` and `DELETE /contacts/{contactId}/tags`. Statera never uses replace-all for a single tag add. A tag write is an insert or a delete of one `(company_id, contact_id, tag)` row.

**Custom fields.** Types named on the contact write schema include text, large text, single select, radio, numeric, monetary (spelled `MonetoryField` on the page), checkbox, multi-select, and file. Values come back as string, number, string array, or object. Only the ids you send change. A monetary custom field is a JSON number. Statera stores a custom money value as integer minor units plus a currency code, or it refuses the field. There is no float column.

**Smart lists.** [Contacts list and Smart Lists 2.0](https://help.gohighlevel.com/support/solutions/articles/155000006504-contacts-revamped-list-view-smartlists) are a saved filter (AND/OR), a column set, a sort, and a share permission (view or edit). They are not a third copy of the contacts. Workflows have a separate “smart list” that is a saved view of **workflows**, not of people ([workflow filters](https://help.gohighlevel.com/support/solutions/articles/155000003974-workflows-advanced-filters-smart-list)). Snapshots copy list definitions, not membership. Statera stores the filter as data. Evaluating it is a query. A dynamic audience is that query run now. A static audience is the set of contact ids materialised at save time, and it does not grow when a contact later matches.

**DND.** Two switches, plus a per-channel object.

| Switch | Meaning on the v3 contact page |
|---|---|
| `dnd: true` | Blocks every outbound channel. Does not write `dndSettings`. Omitted means treat as false. |
| `dndSettings.{call,email,sms,whatsApp,gmb,fb}` | `active`, `inactive`, or `permanent`. Omitted channel means `inactive`. `active` or `permanent` blocks that channel. `dnd: true` blocks even when the channel says inactive. |
| `inboundDndSettings.all` | `active` or `inactive` only. `active` blocks inbound calls and SMS from the contact. Any other key is `422`. |

`permanent` is the platform’s opt-out bit. Create rejects `permanent` on every channel with `401`. Update can set email to `permanent` and can reverse a permanent email. Changing `sms` or `whatsApp` to or from `permanent` is `401`. Changing `call`, `gmb`, or `fb` to or from `permanent` is `400`. Sending `permanent` again when it is already permanent only replaces `message` and `code`. Source: [Update Contact](https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact).

The help center adds the operational causes. Email DND is set on unsubscribe, spam complaint, or a hard bounce. SMS DND is set on STOP-class keywords or provider errors `30003`, `30004`, `30005`, `30006`. `30004` is also documented as “Do not want SMS/DND enabled.” Channels named in the DND article: Email, SMS, Calls, Facebook Messenger, Google Business Profile, WhatsApp. The workflow action can set inbound or outbound, all channels or one channel. Sources: [DND](https://help.gohighlevel.com/support/solutions/articles/48001214849-how-to-use-do-not-disturb-dnd-), [DND action](https://help.gohighlevel.com/support/solutions/articles/155000003270-workflow-action-dnd-contact), [SMS error trigger](https://help.gohighlevel.com/support/solutions/articles/155000003201-messaging-error-code-sms-trigger), [messaging policy](https://help.gohighlevel.com/support/solutions/articles/48001213941-messaging-policy).

Permanent SMS DND, on the policy page, is not cleared from the UI. The contact must text START, YES, or UNSTOP. Temporary DND **can** be cleared by the agency. That second sentence is the DSGVO hole: a withdrawal of consent is not a preference an employee toggles off. Statera splits the bits.

| Statera row | Who may set it | Who may clear it |
|---|---|---|
| `dnd` channel block, status `active` | User, workflow, inbound STOP | User, with an audit link. An agent cannot. |
| `dnd` status `permanent` | Inbound STOP, hard bounce, carrier code mapped to opt-out | Only a new inbound keyword that the policy lists (START / YES / UNSTOP) or a new **consent proof** for that channel. Not an agent. Not a workflow. |
| `consent` | A form or a logged statement, with the text hash | Never deleted. A later withdrawal is a new row. The latest row for `(contact, channel, purpose)` wins. |

Legal bases Statera stores, matching the three the help article names and DSGVO Art. 6: `consent`, `contract`, `legitimate_interest`. Promotional SMS, WhatsApp, and email require `consent` for that channel plus a proof row (`text_sha256`, `captured_at_ms`, `source`). A contractual message (the appointment the person just booked, the invoice they asked for) may use `contract`. `legitimate_interest` never authorises a bulk send. The tag `Consent` is not the proof. The proof is the row. Global `dnd` and a missing proof both refuse the send. Either one is enough.

**Attribution.** `attributionSource` is first touch. `lastAttributionSource` is last touch. Fields present on the contact schema: `url`, `campaign`, `utmSource`, `utmMedium`, `utmContent`, `referrer`, `campaignId`, `fbclid`, `gclid`, `msclikid`, `dclid`, `fbc`, `fbp`, `fbEventId`, `userAgent`, `ip`, `medium`, `mediumId`. Opportunity search can also return an `attributions` array (“first and last touch”). Statera stores two rows per contact, `touch = first | last`, with the keys that actually arrived. Unknown keys are kept in `extra_json` so `msclikid` is not “corrected” into `msclkid` on import and then fails a round trip. `ip` is personal data. It is stored only on the attribution row, not copied onto the partner, and a snapshot never includes it.

### 1.3 Opportunities and pipelines

Create: `POST /opportunities` with sub-account token, scope `opportunities.write`, `Version: v3`. Required: `pipelineId`, `locationId`, `name` (max 255), `status`. Optional: `pipelineStageId`, `contactId`, `monetaryValue` (number `>= 0`), `forecastExpectedCloseDate`, `forecastProbability`, `assignedTo`, `lostReasonId` (only meaningful when `status = lost`; unknown ids are stored as null), `customFields`. Source: [Create Opportunity](https://marketplace.gohighlevel.com/docs/ghl/opportunities/create-opportunity).

`contactId` may be omitted. A contactless opportunity is never a duplicate. Unless the location sets `allowDuplicateOpportunity`, a second opportunity for the same contact in the same pipeline is `400` `OPPORTUNITY_NO_DUPLICATE` with `meta.existingId`. Upsert, on the opportunities index, returns `201` either way and reports `new: true | false`. Search is `POST /opportunities/search` with filters, sort, and `searchAfter`. Deletions are absent from search. The docs say to follow `OpportunityDelete`. Creating or updating an opportunity does not change the contact’s `dateUpdated`. Sync the two streams separately. Source: [opportunities index](https://marketplace.gohighlevel.com/docs/ghl/opportunities/opportunities).

Returned timestamps that matter: `lastStatusChangeAt`, `lastStageChangeAt`, `createdAt`, `updatedAt`. Forecast fields (`forecastProbability` 0–100, `forecastSlippageCount`, `forecastDaysSlipped`) are reporting numbers, not money. Statera stores probability as integer basis points or as an integer percent 0–100. It does not store a float.

**Status.** `open`, `won`, `lost`, `abandoned`. These are orthogonal to Statera commercial documents.

| Status | Statera commercial effect |
|---|---|
| `open` | Pipeline card only. |
| `won` | Eligible for `convert`. Does not post by itself. |
| `lost` | No document. Optional `lost_reason_id`. |
| `abandoned` | No document. Distinct from `lost` so a report can tell “we stopped” from “they said no.” |

`convert` is idempotent on `(company_id, opportunity_id, target)` where `target` is `quote | order | invoice | reservation`. The first call drafts the target from the contact, the pipeline, and `amount_minor` if a currency was resolved. A second call returns the same draft id. Posting the invoice goes through `Ledger.lean` and, if an agent caused it, `AgentGate.lean`. A workflow action is allowed to **draft**. It is not allowed to **post**. `amount_minor` is integer. A HighLevel `220` in EUR becomes `22000` only when the location currency is EUR and the scale is the ISO 4217 minor-unit exponent for that currency (EUR → 2). The exponent comes from the currency table already used by the ledger, not from a guess that every currency has two decimals. Unknown currency or a value that is not an integer after scaling: draft is refused, raw text is kept on `crm_opportunities.vendor_amount_text`.

Multi-pipeline is native: many pipelines per company, ordered stages per pipeline, one opportunity in one stage. Moving stage writes `last_stage_change_at` and a thread event. It does not move money.

### 1.4 Unified conversations

The inbox is the product surface agencies notice. The API is more awkward than the UI, and the spec follows the API.

- Conversation-provider docs: scope `conversations.write` “Create/Update/Delete conversation. **One conversationId is maintained per contact.**” Source: [Conversation providers](https://marketplace.gohighlevel.com/docs/marketplace-modules/ConversationProviders/).
- `GET /conversations/{conversationId}` returns `contactId`, `locationId`, `unreadCount`, and a numeric `type`: `1` Phone, `2` Email, `3` Facebook Messenger, `4` Review, `5` Group SMS, `6` Internal Chat (marked coming soon). Source: [Get Conversation](https://marketplace.gohighlevel.com/docs/ghl/conversations/get-conversation).
- Inbound add, `POST /conversations/messages/inbound`, takes `type` in `SMS | Email | WhatsApp | GMB | IG | FB | Custom | WebChat | Live_Chat | Call`. Either `conversationId` or `contactId` is required. Source: [Add inbound message](https://marketplace.gohighlevel.com/docs/ghl/conversations/add-an-inbound-message).
- `InboundMessage` webhook fields seen: `type`, `locationId`, `contactId`, `conversationId`, `messageId`, `body`, `contentType`, `messageType`, `direction`, `dateAdded`, `attachments`, `status`. Source: [InboundMessage](https://marketplace.gohighlevel.com/docs/webhook/InboundMessage).
- Message export by location is cursor-paged. Omitting `channel` returns non-email types. `channel=Email` is separate. Group chat and activity messages (opportunity updates, appointments) are **not** in the export. Cursor validity on that page is 2 minutes. Source: [export messages](https://marketplace.gohighlevel.com/docs/2021-07-28/ghl/conversations/export-messages-by-location/).

So the public model is: a contact has a conversation id, and each message has a channel. The numeric `type` and the string `messageType` are two enums for the same idea. Statera does not keep both.

**Mapping onto `statera.thread/1`.** One thread per `(company_id, contact_id)`. Channel lives on the event, not on a second thread. Inbound SMS, WhatsApp (OpenWA), email (SMTP), webchat, Facebook, Google Business Profile, and a missed-call marker append to that thread. The envelope already in `connectors.rs` is the contract:

```json
{
  "spec": "statera.thread/1",
  "id": "ghl:InboundMessage:<messageId>",
  "time": "2021-11-26T12:41:02.193Z",
  "source": "leadconnector",
  "type": "message.inbound",
  "actor": { "email": "", "external_id": "<contactId>" },
  "thread": { "model": "crm.contact", "id": "<statera contact id>" },
  "data": { "channel": "sms", "body": "…", "vendor_conversation_id": "…" }
}
```

`id` is the deduplication key, matching `thread_events.event_id`. A replay is `DuplicateNoop` and does not send. Companions that Statera already speaks:

| Channel | Who transports | Who records |
|---|---|---|
| Email, one human reply | SMTP adapter or the existing mail hook | Statera thread |
| Bulk newsletter | Listmonk | Listmonk owns the campaign. A send-complete webhook becomes a thread event. Listmonk does not read the ledger. |
| WhatsApp | OpenWA | Statera thread. DND for `whatsapp` is checked before the adapter is called. |
| SMS | A carrier adapter (Twilio or LC Phone during a migration). The binary does not contain a carrier. | Statera thread, after the DND and consent check |
| Internal staff chat | Campfire | Not the customer thread. A customer message is never posted into Campfire as if it were a staff room. |
| Webchat | A thin widget that posts `statera.thread/1` | Statera thread |

HighLevel’s internal chat (`type` 6, “coming soon”) is Campfire. It is not a CRM conversation.

Outbound from a workflow is a thread event of type `message.outbound` written **only after** the DND, consent, quiet-window, and idempotency checks pass. The adapter is then asked to deliver. If the adapter fails, the thread row stays, status `failed`, and a retry uses the same idempotency key. It does not insert a second outbound row.

### 1.5 Workflow engine

This is the moat, and it is also where the money leaks. The v3 definition, for accounts that are allowed to call it, is a DAG plus two fields that make it not quite a DAG: `edges[].goto` and goal steps that jump. Source: [create workflow](https://marketplace.gohighlevel.com/docs/llms/v3/workflows.md).

```text
definition
  name                 string, max 500
  source.system        who authored it
  triggers[]           may be empty (another workflow or the API can still enroll)
    type               string key, schema from GET /workflows/step-types
    conditions[]
    scheduleConfig     only on scheduler triggers: stopAt epoch ms UTC, skipWeekends
  triggerRelation      accepted, ignored, stored as "or"
  actions[]
    id                 stable across updates; in-flight contacts stay on a step only while its id stays
    type               step-type key
    attributes         shape depends on type
  edges[]
    from, to
    branch             on if/else: a branch id, or "no" for the else lane
    goto               true means this edge loops back
  settings
    allowReEntry
    allowMultipleOpportunities
    stopOnResponse
    timezone           "account" | "contact"
    window             condition, start "HH:mm", end, days (example uses 0 = Sunday)
  version              opaque counter; echo it; stale value is 422; not always an integer
```

Workflows are created in `draft`. Publish is a separate status call and a separate scope (`workflows.publish` is named on the definition page). Delete stops in-flight enrollments. That is permanent. Logs are kept 60 days. Aggregate queries default to 30 days and may not exceed 30 days. Step outcomes the aggregate page names include `added_to_workflow`, `success`, `error`, `failed`, `failed_retry_limit_reached`, `retry`, `skipped` (the text says this covers DND, a time window, or missing data), `waiting`, `wait_finished`, `finished`, `contact_merged`. A new status can appear. Treat unknown as other.

Rate limit on this API is two budgets. The integration budget is the normal daily and 10-second limit, visible in `X-RateLimit-*`. The sub-account has a second 10-second budget that **no header reports**. A `429` while both remaining counters are above zero means that second budget is spent. `Retry-After` is not sent. Source: the 429 text on [workflows.md](https://marketplace.gohighlevel.com/docs/llms/v3/workflows.md).

**Triggers the help center actually names** (UI names, not `type` keys):

| UI name | What the page says | Source |
|---|---|---|
| Call Status | Fires on busy, canceled, voicemail, completed, or not answered | [Call Status](https://help.gohighlevel.com/support/solutions/articles/155000002552) |
| Customer Replied | Fires on a reply. Filters include channel and phrase. | [Customer Replied](https://help.gohighlevel.com/support/solutions/articles/155000002677-workflow-trigger-customer-repli) |
| Contact DND | Fires when DND changes. Filters include direction and channel. | [Contact DND](https://help.gohighlevel.com/support/solutions/articles/155000002673-workflow-trigger-contact-dnd) |
| Customer Booked Appointment, Appointment Status | If/Else appointment filters exist only after these triggers. Status examples include no-show and cancelled. | [If/Else appointment filters](https://help.gohighlevel.com/support/solutions/articles/155000004050-if-else-workflow-action-appointment-filter-options) |
| Messaging Error - SMS | Undelivered SMS with a carrier code (`30003`–`30008`, `30023`, `30032`, `30034`, `21408`, `21606`) | [SMS error trigger](https://help.gohighlevel.com/support/solutions/articles/155000003201-messaging-error-code-sms-trigger) |
| Form submitted, tag, trigger link, email, appointment | Named as **goal** types, not only as entry triggers | [Goal Event](https://help.gohighlevel.com/support/solutions/articles/155000003328-action-goal-event) |

Webhook equivalents that a migration can rely on without the workflow API: `ContactCreate`, `ContactDndUpdate`, `ContactTagUpdate`, `InboundMessage`, `OpportunityCreate`, `OpportunityStageUpdate`, `OpportunityStatusUpdate` (index: status field updated), and `InvoicePaid` (listed, body not fetched). A stage-change trigger in Statera is the internal commit of a stage update, not a poll.

**Conditions.** If/Else is an action that splits the path. The help page says it evaluates contact data and routes. Its FAQ tells the builder to insert a Wait (“wait for the event **or** a timeout”) **before** the If/Else when the condition depends on something that has not happened yet. Inference, marked as such: If/Else itself does not wait. Branches are ordered. The edge label for the else lane in the API is `no`. AND/OR inside a branch is described across the help article and the builder. A contact with no matching branch follows the else edge. If that edge is missing, the enrollment ends. Statera requires the else edge. A definition without it is rejected at admit time.

**Delays, three kinds that are public.**

1. A wait step that delays a duration. The actions list calls it “delays the workflow for a specific time.” The step-type key is whatever `step-types` returns for that account. Source: [actions list](https://help.gohighlevel.com/support/solutions/articles/155000002294-webhook-action).
2. Wait for an event or a timeout, named on the If/Else page.
3. A workflow send window: `settings.window` plus `settings.timezone` of `account` or `contact`. Start and end are `HH:mm`. This is the quiet-hours control the API actually documents. It is not a German statute. Statera keeps the window, and adds a company default. For a company whose country is `DE`, the default promotional window is the company’s configured local window, stored as data (`window_start_minute`, `window_end_minute`, IANA zone). The kernel does not contain the number `20`. A promotional send outside the window is **deferred**, not dropped and not sent twice when the window opens (the idempotency key is unchanged).

**Actions Statera implements inside the binary.** Send message (after the gates), add tag, remove tag, set DND, move pipeline stage, enroll or stop another workflow, emit a signed outbound webhook, draft a quote or a task, append a thread note. **Actions Statera does not implement as code inside the workflow:** raw HTTP to an arbitrary host with the company’s secrets, Python, “execute code”, a carrier call that skips DND, a ledger post, a snapshot push into another company.

**AI reply.** A step type `agent_reply` may draft text. Sending it is a normal send: DND, consent, quiet window, idempotency, and `AgentGate`. If the draft’s side effect is money (a discount, a refund, a quote above `max_auto_commit_minor`), the gate returns `denyNeedsHumanCosign` unless `human_cosigned`. Simulation mode appends nothing. This is the existing six theorems in `AgentGate.lean`, applied to a new model id `crm.workflow`. The workflow engine does not get its own, wider gate.

**Goals.** A goal step can pull a contact forward when the goal fires (form, tag, link, appointment, email). If the contact reaches the step without the goal, the builder chooses end, continue, or wait. “Wait until the goal is met” plus a `goto` edge is the loop. Statera admits a `goto` edge only when the edge carries `max_visits` as a positive integer chosen in the definition. The enrollment stores `visits`. The next fire past `max_visits` stops the enrollment with reason `stopped_budget`. There is no infinite execution, because the counter is finite and the admit rule rejects a goto without one.

**Re-entry.** `settings.allowReEntry` false means a second enrollment of the same contact in the same workflow is rejected while the first exists, and also after it finished, unless the definition is edited to allow it. `allowMultipleOpportunities` is a separate bit and does not reopen a closed enrollment. `stopOnResponse` ends the enrollment when an inbound message on that contact is committed. The stop is a row, not a best effort.

### 1.6 Calendars, forms, reputation

**Calendar types** on Create Calendar: `round_robin`, `collective`, `class_booking`, `service_booking`, `personal`, `event`. Team members are required for round robin, collective, class, and service. A personal calendar has exactly one. `eventType` for round robin is `RoundRobin_OptimizeForAvailability` or `RoundRobin_OptimizeForEqualDistribution`. `teamMembers` on update **replaces the whole list**. A collective update must include `teamMembers` with at least one `isPrimary: true`. Source: [Calendars](https://marketplace.gohighlevel.com/docs/ghl/calendars/calendars), [Create Calendar](https://marketplace.gohighlevel.com/docs/ghl/calendars/create-calendar/).

Help-center rules that the API page does not repeat as numbers: a collective calendar is built with at least two members and can hold up to 100; a slot exists only when every member is free; the primary owner becomes the appointment owner. Round robin checks availability and either fills the first free member or rotates for an equal count. Class booking is one host, many seats, and the class overview says the seat cap is 9,999. Sources: [collective](https://help.gohighlevel.com/support/solutions/articles/155000003557-creating-collective-booking-calendars), [collective overview](https://help.gohighlevel.com/support/solutions/articles/155000000578-collective-bookings-calendar-overview), [round robin](https://help.gohighlevel.com/support/solutions/articles/155000001485-round-robin-calendars-the-setup-guide), [distribution](https://help.gohighlevel.com/support/solutions/articles/155000001484-round-robin-calendars-appointment-distribution-logic), [class overview](https://help.gohighlevel.com/support/solutions/articles/48001236022-class-booking-calendar-overview).

Free slots: `GET /calendars/{calendarId}/free-slots`. `startDate` and `endDate` are epoch milliseconds. The range cannot exceed 31 days. **`endDate` is exclusive** (the page’s own example: a single local day ends at the next local midnight). Optional `timezone` (IANA), `userId` / `userIds`, and `duration` in minutes. Dates with no slots are omitted. Source: [Get Free Slots](https://marketplace.gohighlevel.com/docs/ghl/calendars/get-slots).

Appointments carry `startTime` and `endTime` as ISO 8601. The block-slot page says a time **without an offset is read as UTC**. Status values seen: `new`, `confirmed`, `cancelled`, `showed`, `noshow`, `invalid`, and `completed` / `active` are also accepted. A status-only update **skips the free-slot check**. `ignoreFreeSlotValidation: true` skips the check on create, and an RRULE is applied only when that flag is true. Source: [create appointment schema](https://marketplace.gohighlevel.com/docs/ghl/calendars/create-appointment.md), [block slots](https://marketplace.gohighlevel.com/docs/ghl/calendars/create-block-slot).

That flag is the double-book hatch. Statera has no equivalent on the confirmed path. A resource (person, room, equipment, class seat) is a `Reservation` with `[start_ms, end_ms)`. Confirming an overlap is `rejectedOverlap`. Touching endpoints are allowed. Both theorems already exist in `proof/SubscriptionsAndRental.lean`. S6 reuses them for calendar resources. It does not define a second overlap predicate. Round robin is “pick a resource that is free,” not “skip the check.” Collective is “every listed resource is free.” Class seats are N distinct seat resources, or one resource with a remaining-seat counter that cannot go below zero. The counter is an integer. A float `priority: 0.5` on a team member is a HighLevel example. Statera stores assignment weight as a positive integer.

The optional calendar **UI** is Cal.diy (`ConnectorKind::CalCom` already in `connectors.rs`). Statera owns the reservation rows and the overlap proof. Cal.diy can paint a booking page. It cannot confirm a row Statera rejected. A HighLevel import of an appointment uses the same `confirmReservation`. `ignoreFreeSlotValidation` on the source payload is ignored.

**Forms.** Conditional logic inside a form is local: redirect, show a message, disqualify. It is not the workflow DAG. Source: [form conditional logic](https://help.gohighlevel.com/support/solutions/articles/155000001314). Statera’s form is a signed field list (`text`, `bool`, `int`, `minor`, `date`, `email`, `phone_e164`, `consent`). Submit upserts the contact by E.164 phone or lowercased email inside one transaction, writes a consent proof if a consent field was ticked, and enrolls workflows whose trigger is `form_submitted` for that form id. A disqualify result stores the submission and does not enroll. Funnels, websites, and the page builder are not in the binary. A static HTML page or an Omarchy site posts the same JSON.

**Reputation.** Review requests go out by SMS, email, and WhatsApp. The settings page describes a first send after check-in and a repeat interval “until clicked.” A workflow action “Review Request” can send on a trigger such as appointment status. The contact object counts `reviewEmailSent` and `reviewSmsSent`. Sources: [review messages](https://help.gohighlevel.com/support/solutions/articles/48000980328-how-to-customize-the-review-request-messages-sms-email-), [custom SMS templates](https://help.gohighlevel.com/support/solutions/articles/155000005916-how-to-personalize-review-requests-using-custom-sms-templates).

The pages read do not publish a maximum number of repeats, and they do not forbid asking only the people who were marked happy. Statera’s rule, ours: at most one review request per `(company_id, contact_id, channel, source_document)`. `source_document` is the invoice, the appointment, or the order. A second attempt is rejected. The request is a normal outbound message, so DND, consent, and the quiet window apply. The template cannot contain a condition on a star value. Whether the customer later leaves a review is a thread event, not a gate on the invoice.

### 1.7 Public API and webhooks

**Auth.**

| Mechanism | What the docs say |
|---|---|
| Private Integration Token | Static bearer. Created in agency or sub-account settings. Scopes chosen at creation and editable later without rotating the token. Shown once. Recommended rotation every 90 days. “Rotate and expire later” keeps the old token for 7 days. “Expire now” revokes immediately. API v1 keys are described on this page as end-of-life and unmaintained. |
| OAuth 2.0 | `POST /oauth/token` with `grant_type` `authorization_code`, `refresh_token`, or `client_credentials`. Response: `access_token`, `token_type: Bearer`, `expires_in` (examples 86399 and 86400), `refresh_token`, space-separated `scope`, `userType`, `companyId`, and `locationId` for a location token. |
| Header | `Authorization: Bearer <token>` and `Version`. |
| Scopes | Per endpoint. Examples read: `contacts.write`, `opportunities.write`, `workflows.readonly`, `workflows.write`, `workflows.delete`, `workflows.logs`, `conversations.readonly`, `conversations.write`, `conversations/message.readonly`, `conversations/message.write`, `locations.readonly`, `oauth.write`. The scope catalog is [Scopes](https://marketplace.gohighlevel.com/docs/Authorization/Scopes). A token must carry every scope the endpoint lists. |

**Limits, marketplace apps.** 100 requests per 10 seconds and 200,000 per 24 hours, **per app per location** (or per company, for agency resources). Installing on a second sub-account does not split the first budget. Headers include `X-RateLimit-Limit-Daily`, `X-RateLimit-Daily-Remaining`, `X-RateLimit-Daily-Reset` (milliseconds). Over the limit: `429` with `{"statusCode":429,"message":"Too Many Requests"}` before the handler runs. Source: [Rate limits](https://marketplace.gohighlevel.com/docs/other/rate-limits). The workflow API’s second, header-less budget is additional (section 1.5).

**Routes a migration uses.** All under `https://services.leadconnectorhq.com`.

| Resource | Routes that were read |
|---|---|
| Locations | `GET /locations/{locationId}` (`locations.readonly`, agency or sub-account) |
| Contacts | `POST /contacts/`, `PUT /contacts/{contactId}`, lookup by email or phone, tags sub-routes, `GET` by id |
| Opportunities | `POST /opportunities`, `POST /opportunities/search`, upsert as described on the index |
| Conversations | `GET /conversations/{conversationId}`, `POST /conversations/messages/inbound`, export by location |
| Calendars | `POST /calendars`, `GET /calendars/{calendarId}/free-slots`, appointments, block slots |
| Workflows | `GET /workflows/?locationId=`, `GET /workflows/{id}/definition`, `POST /workflows/`, logs. Allow-listed. |
| OAuth | `POST /oauth/token`, `POST /oauth/locationToken` |

**Webhook envelope.** Marketplace subscriptions are configured on the app. Bodies observed share `type`, `locationId`, and a record id. The integration guide’s test body also has `timestamp` and `webhookId`. Opportunity log examples add `webhookId` as well. The receiver is told to return `200` even when processing fails, which means a buggy receiver is not retried for that failure mode. Statera does the opposite for its own ingest: a bad signature is rejected, a good duplicate is `200` with `DuplicateNoop`, and a database failure is a `5xx` so the sender can retry. The idempotency key makes the retry safe.

Signatures, from the integration guide and the provider-outbound page:

| Header | Algorithm | Where it is sent |
|---|---|---|
| `X-GHL-Signature` | Ed25519 over the **raw** body | Current. Provider outbound says this one is sent. |
| `X-WH-Signature` | RSA-SHA256 | Legacy, on some OAuth app webhooks. Provider outbound says it is **not** sent on the conversation-provider delivery URL. |

The Ed25519 public key is published on [Webhook Integration Guide](https://marketplace.gohighlevel.com/docs/webhook/WebhookIntegrationGuide/) and [ProviderOutboundMessage](https://marketplace.gohighlevel.com/docs/webhook/ProviderOutboundMessage). Statera pins that key in config for a migration listener and refuses a body that does not verify. The PEM is not compiled in as a forever constant. A workflow action that POSTs to a URL the user typed is a different thing. This session did not find a signature specification for that action. Those callbacks are not trusted as HighLevel webhooks. They are accepted only on `POST /threads/hooks/leadconnector` with the companion HMAC already implemented for `statera.thread/1`.

Event names seen in the index or on a fetched page, enough to import without guessing payloads that were not opened:

`ContactCreate`, `ContactDndUpdate`, `ContactTagUpdate`, `InboundMessage`, `ConversationUnreadWebhook`, `OpportunityCreate`, `OpportunityStageUpdate`, plus index entries for opportunity status, monetary value, and assigned-to updates, `InvoicePaid`, appointment events, and `INSTALL` / uninstall. Payload fields are taken from the event’s own page at import time. A field not on that page is not required.

**Import order.** Locations → custom-field definitions → tags → contacts (upsert by E.164, then by lowercased email) → DND normalised to the v3 lower-camel keys → consent proofs only where a real proof exists, never from a tag alone → pipelines and stages → opportunities with `vendor_amount_text` held until currency resolves → messages into `thread_events` → appointments through `confirmReservation` → workflows only if the definition endpoint returns 200. A `403 WORKFLOW_API_NOT_ENABLED_FOR_LOCATION` stops the workflow part and leaves a row `import_status = workflow_api_disabled`. It does not fail the contact import.

---

## 2. What Statera owns, and what it refuses to absorb

The binary stays the ledger, the stock, the company wall, and this growth kernel. Companions already named in `connectors.rs` keep the jobs they are better at. HighLevel’s bundle is the list of jobs. It is not the architecture.

| Capability | Owner | Why |
|---|---|---|
| Contact, E.164 phone, email, tags, custom fields | Statera | Dedup and the company wall have to be in the same transaction as the send decision. |
| Consent proofs and DND | Statera | A companion that can clear an opt-out is the bug. |
| Pipelines, stages, opportunity status, integer value | Statera | Won-to-quote conversion posts through the ledger. |
| Workflow definition, enrollment, step idempotency, goto budget, quiet window | Statera | This is the moat, and it is the thing that has to be proved. |
| Resource calendar and `[start_ms, end_ms)` | Statera | Already proved for rentals. |
| Signed snapshot file | Statera | Same signature path as extension packs. |
| Review-request cap and the outbound row | Statera | The cap is a theorem. The pretty landing page is not. |
| Customer thread timeline | Statera `thread_events` | One append-only log, `ML-DSA-65`. |
| Bulk newsletter composition and lists | Listmonk | A mail transfer agent inside the ERP is how binaries get large and how one bug emails a country. |
| Booking page UI | Cal.diy, optional | Statera confirms or rejects. The page only displays free slots Statera computed. |
| Staff chat | Campfire | Not the customer timeline. |
| WhatsApp transport | OpenWA | Statera decides whether the message may be sent. |
| SMS and voice transport | Carrier adapter | No LC Phone wallet, no markup, no “suspended but still texting.” |
| Human email transport | SMTP | One mailbox. Not a second CRM. |
| Funnels, website builder, membership sites, courses, WordPress | Not in this binary | A static page can post a form. A site builder is a different product. |
| Google / Facebook ad sync, Yext listings | Not in this binary | Attribution **stores** the click ids a form already collected. It does not call the ad network. |
| Conversation AI that sends by itself | Draft only, behind `AgentGate` | The model can propose. The kernel sends. |

A workflow step that needs Listmonk creates a draft campaign id and a thread note. It does not open an SMTP session. A step that needs WhatsApp calls OpenWA with a payload that has already passed the gates. The adapter’s HTTP client lives behind that call, not inside the evaluator.

---

## 3. Failure modes, and the theorem that forbids each one

Each row is a behaviour described in a public HighLevel page or in the Reddit thread cited. The Lean name is a **candidate** for `proof/GrowthAndWorkflows.lean`. It is not yet a checked file.

### 3.1 Runaway workflow loops and runaway SMS

`edges[].goto` is a loop by the API’s own definition. Goal steps can wait until a condition and then fall through a send the contact already received. The missed-call page says the built-in text-back fires **for every missed call**, even when the caller retries at once, and suggests a workflow with a wait “20+/- min” or a tag filter. That “20” is their suggestion, not a constant we copy. Reddit: the same SMS twice after a CSV import, from duplicate contacts or from re-entry on a tag. [Reddit r/GoHighLevelDIY, 2026-12-04](https://www.reddit.com/r/GoHighLevelDIY/comments/1ycq6gp/contacts_got_the_same_sms_twice_after_a_csv/).

- `goto_requires_budget` — a definition with `goto = true` and no positive `max_visits` is not admitted.
- `visit_budget_bounds_enrollment` — if `visits = max_visits`, the next goto does not fire the target step. The enrollment ends `stopped_budget`.
- `step_effect_idempotent` — two evaluations of the same `(company, enrollment, step, effect_key)` produce one outbound row.
- `missed_call_gap` — a missed-call action declares `min_gap_ms > 0`. A second send for the same `(company, contact, caller_e164)` closer than that gap is rejected. The gap is data on the definition.

### 3.2 Duplicate sends on retry and re-entry

Create Contact tells the caller that a timeout retry can duplicate. Update tells the caller that `If-Match` does nothing. Webhook receivers are told to return 200 even when processing failed, so the vendor’s retry story is weak. `allowReEntry` will enroll again on the next trigger.

- `reentry_off_is_once` — with `allow_reentry = false`, a second enrollment for `(company, workflow, contact)` is rejected.
- `webhook_replay_is_noop` — an inbound id that is already in `thread_events` does not append an audit link and does not enroll. This is the store behaviour `ingest_thread_webhook` already has, lifted into the growth proof.
- `upsert_contact_is_unique` — inside one transaction, two rows cannot share `(company_id, email_lower)` or `(company_id, phone_e164)` when that channel is non-empty. The second insert updates the first.

### 3.3 DND, consent, and quiet hours

Global `dnd` blocks every channel and does not update `dndSettings`, so a reader that looks only at the channel map will send. Capitalised webhook keys do not round-trip into v3. Temporary DND can be cleared by the agency. The policy page still allows MissedCallTextBack while the account is suspended. Tags that were meant to remember “Consent” are replace-all. A window exists, but a step can be configured without one, and the account timezone and the contact timezone are different fields (`settings.timezone` is `account | contact`).

- `no_send_when_blocked` — a send is refused when global `dnd` is set, or the channel status is `active` or `permanent`, or a promotional purpose has no latest consent row of basis `consent` for that channel.
- `agent_cannot_clear_permanent_opt_out` — an agent action that sets a `permanent` channel to `inactive` is denied, with or without `human_cosigned`. A user action needs a new consent row or a listed inbound keyword. This is stricter than `AgentGate`’s posted-record rule, and it is specific to this slice.
- `quiet_window_defers_once` — a promotional send whose local minute is outside the window writes a single deferred job. Opening the window delivers that job and does not create another.
- `tag_replace_cannot_drop_consent` — consent is not a tag. Changing tags does not change `crm_consent`.

### 3.4 Missed-call and webhook races

The text-back feature and a workflow with a Call Status trigger can both fire. Export cursors last 2 minutes. Opportunity updates do not bump the contact’s `dateUpdated`, so a sync that trusts the contact clock misses the deal. Inbound and the workflow that replies can pass each other.

- `one_reaction_per_call` — one `(company, call_id, action_kind)` row. The built-in text-back and the workflow are the same action kind `missed_call_sms`, so the second writer loses.
- `stage_event_does_not_depend_on_contact_clock` — enrollment on stage change keys off the opportunity event id, not `contact.dateUpdated`.

### 3.5 Merge splits the person in two

Merging leaves goals and trigger links on the old id (practitioner reports, not re-verified against the workflow-action page). A late `InboundMessage` for the dead id opens a new conversation. DND on the loser can be dropped if the survivor’s channel map is copied over the top.

- `merge_keeps_stricter_dnd` — after merge, a channel is `permanent` if either side was `permanent`, else `active` if either side was `active`, else `inactive`.
- `merge_retargets_aliases` — the losing id is an alias. A webhook that names it appends to the survivor’s thread and does not create a contact.
- `merge_keeps_consent_rows` — consent rows are copied onto the survivor. None are deleted.

### 3.6 Double booking and timezones

`ignoreFreeSlotValidation` skips the check. A status-only update skips it. A timestamp without an offset is UTC on the block-slot page. Free-slot `endDate` is exclusive, and the range cap is 31 days, so a client that sends an inclusive end double-counts or drops a day. User, calendar, location, and contact timezones are different objects. The workflow window picks only two of them (`account` or `contact`).

- Reuse `invalid_interval_rejected`, `overlapping_reservation_rejected`, and `endpoint_touch_allowed` from `SubscriptionsAndRental.lean`. No new overlap definition.
- `no_ignore_overlap_flag` — the confirm function has no boolean that turns `rejectedOverlap` into `confirmed`.
- `offset_required` — a booking whose source timestamp has no offset is stored as `needs_zone` and is not confirmed.

### 3.7 Snapshot overwrite

Load can override a conflicting asset. Refresh-then-push updates linked sub-accounts. There is no integer version in the public snapshot. A workflow definition at least has a counter that rejects a stale write with `422`, and that counter is fractional, so it is a poor template.

- `snapshot_apply_never_deletes_operational_rows` — apply does not delete contacts, consent, thread events, journal moves, or reservations.
- `snapshot_stale_version_rejected` — if the destination asset’s integer version is greater than the snapshot’s expected version and the asset id is not in the explicit override set, apply does not write it.
- `snapshot_override_keeps_previous_hash` — an override writes the new body and the audit payload contains the previous body hash.

### 3.8 Vendor lock-in and unmarked-up usage

The $497 tier is sold as SaaS mode plus rebilling with markup. Workflows can send SMS, and the messaging policy counts missed-call texts toward the daily ramp. There is no public minor-unit wallet in the API pages read. An agency discovers the bill after the loop.

- `unknown_carrier_cost_does_not_auto_send` — a send action whose `amount_minor` is unknown does not take the `allowCommit` path. It stays a draft for a human, or it sends only when the adapter’s price is an integer and `AgentGate` accepts it.
- `workflow_cannot_post_ledger` — no action kind in the admitted set is `post`. Drafting a quote is allowed. Posting it is the ledger.

### 3.9 Contactless and duplicate opportunities

A retry of Create Opportunity, or a contact who already has a deal in that pipeline, is `OPPORTUNITY_NO_DUPLICATE` unless the location allows duplicates. Contactless deals are never duplicates, so a retried contactless create **will** duplicate. The create page does not mention `Idempotency-Key`.

- `opportunity_idempotent_on_vendor_id` — two imports of the same HighLevel opportunity id yield one row.
- `one_open_deal_per_pipeline` — with company setting `allow_duplicate_opportunity = false`, a second `open` opportunity for the same contact and pipeline is rejected and the existing id is returned.

### 3.10 Review-request storms

“Until clicked, repeat” has no published cap on the pages read. The first SMS also gets the compliance footer. A workflow and the reputation scheduler can both send.

- `one_review_request_per_source` — a second insert of `(company, contact, channel, source_document)` is rejected.
- `review_request_is_a_normal_send` — the row is inserted only when `no_send_when_blocked` would allow that channel.

---

## 4. Slice S6 shapes

Conventions already in the tree: `company_id INTEGER NOT NULL`, money as `INTEGER` minor units with `CHECK (>= 0)`, no float column, audit append through the existing `ML-DSA-65` chain, agent sends through `evaluateAgentAction`. New model ids for the gate: `crm.contact`, `crm.opportunity`, `crm.workflow`, `crm.reservation`, `crm.snapshot`, `crm.review_request`.

### 4.1 Rust

```rust
pub enum Channel {
    Sms, Email, Whatsapp, Call, Fb, Gmb, Webchat, Ig,
}

pub enum DndStatus { Inactive, Active, Permanent }

pub enum ConsentBasis { Consent, Contract, LegitimateInterest }

pub enum OppStatus { Open, Won, Lost, Abandoned }

pub enum ConvertTarget { Quote, Order, Invoice, Reservation }

pub struct ContactKey {
    pub company_id: u64,
    pub email_lower: Option<String>,
    pub phone_e164: Option<String>,
}

pub struct SendIntent {
    pub company_id: u64,
    pub contact_id: u64,
    pub channel: Channel,
    pub purpose: &'static str,       // "promo" | "transaction" | "review" | "missed_call"
    pub idempotency_key: String,
    pub amount_minor: Option<u64>,   // None means the carrier price is not known
    pub local_minute: u32,           // minute of day in the window's zone, 0..1440
}

pub struct WorkflowEdge {
    pub from: String,
    pub to: String,
    pub branch: Option<String>,      // None, Some(branch_id), Some("no")
    pub goto: bool,
    pub max_visits: Option<u32>,     // required when goto
}
```

`SendIntent.amount_minor = None` never becomes `allowCommit`. A promotional purpose with `ConsentBasis::LegitimateInterest` never becomes a send. `ConvertTarget::Invoice` builds a draft move. The post is `ledger::post`, not a method on the opportunity.

### 4.2 Theorem candidates

File: `proof/GrowthAndWorkflows.lean`. Namespace `Statera.Growth`. Zero `sorryAx`. Names:

1. `goto_requires_budget`
2. `visit_budget_bounds_enrollment`
3. `step_effect_idempotent`
4. `reentry_off_is_once`
5. `no_send_when_blocked`
6. `agent_cannot_clear_permanent_opt_out`
7. `quiet_window_defers_once`
8. `one_review_request_per_source`
9. `snapshot_apply_never_deletes_operational_rows`
10. `snapshot_stale_version_rejected`
11. `unknown_carrier_cost_does_not_auto_send`
12. `workflow_cannot_post_ledger`
13. `merge_keeps_stricter_dnd`
14. `no_ignore_overlap_flag` (states that the calendar confirm function is `confirmReservation`, which has no bypass)

Overlap itself stays in `SubscriptionsAndRental.lean`. Agent ceilings stay in `AgentGate.lean`. Webhook replay stays the `thread_events` primary key, named again as `webhook_replay_is_noop` so the growth file points at it.

### 4.3 SQLite

WAL, same file as the ledger. Every table has `company_id`. Identifiers that come from HighLevel are `TEXT` in `vendor_id`, never the primary key, so a replay can find them and a local insert does not depend on them.

```sql
CREATE TABLE crm_contacts (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  vendor_id TEXT,
  display_name TEXT NOT NULL DEFAULT '',
  email_lower TEXT,
  phone_e164 TEXT,
  country TEXT,
  timezone TEXT,
  source TEXT,
  contact_type TEXT NOT NULL DEFAULT 'lead',
  dnd_all INTEGER NOT NULL DEFAULT 0 CHECK (dnd_all IN (0, 1)),
  merged_into_id INTEGER,
  created_at TEXT NOT NULL,
  UNIQUE (company_id, vendor_id),
  UNIQUE (company_id, email_lower),
  UNIQUE (company_id, phone_e164)
);

CREATE TABLE crm_contact_channels (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  kind TEXT NOT NULL,             -- email | phone
  value TEXT NOT NULL,            -- lowercased email or E.164
  label TEXT,
  PRIMARY KEY (company_id, contact_id, kind, value)
);

CREATE TABLE crm_dnd (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  channel TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('inactive', 'active', 'permanent')),
  message TEXT NOT NULL DEFAULT '',
  code TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL,
  PRIMARY KEY (company_id, contact_id, channel)
);

CREATE TABLE crm_consent (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  channel TEXT NOT NULL,
  purpose TEXT NOT NULL,
  basis TEXT NOT NULL CHECK (basis IN ('consent', 'contract', 'legitimate_interest')),
  text_sha256 TEXT NOT NULL,
  captured_at_ms INTEGER NOT NULL,
  source TEXT NOT NULL,
  withdrawn_at_ms INTEGER
);

CREATE TABLE crm_tags (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  tag TEXT NOT NULL,
  PRIMARY KEY (company_id, contact_id, tag)
);

CREATE TABLE crm_custom_values (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  field_key TEXT NOT NULL,
  value_text TEXT,
  value_minor INTEGER,
  currency TEXT,
  PRIMARY KEY (company_id, contact_id, field_key),
  CHECK (value_minor IS NULL OR currency IS NOT NULL)
);

CREATE TABLE crm_attributions (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  touch TEXT NOT NULL CHECK (touch IN ('first', 'last')),
  utm_source TEXT,
  utm_medium TEXT,
  utm_content TEXT,
  campaign TEXT,
  click_ids_json TEXT NOT NULL DEFAULT '{}',
  PRIMARY KEY (company_id, contact_id, touch)
);

CREATE TABLE crm_smart_lists (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  filter_json TEXT NOT NULL,
  static_ids_json TEXT,
  UNIQUE (company_id, name)
);

CREATE TABLE crm_pipelines (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  name TEXT NOT NULL
);

CREATE TABLE crm_stages (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  pipeline_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  position INTEGER NOT NULL,
  UNIQUE (company_id, pipeline_id, position)
);

CREATE TABLE crm_opportunities (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  vendor_id TEXT,
  pipeline_id INTEGER NOT NULL,
  stage_id INTEGER NOT NULL,
  contact_id INTEGER,
  name TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('open', 'won', 'lost', 'abandoned')),
  amount_minor INTEGER CHECK (amount_minor IS NULL OR amount_minor >= 0),
  currency TEXT,
  vendor_amount_text TEXT,
  lost_reason_id TEXT,
  created_at TEXT NOT NULL,
  UNIQUE (company_id, vendor_id)
);

CREATE TABLE crm_conversions (
  company_id INTEGER NOT NULL,
  opportunity_id INTEGER NOT NULL,
  target TEXT NOT NULL CHECK (target IN ('quote', 'order', 'invoice', 'reservation')),
  draft_id INTEGER NOT NULL,
  PRIMARY KEY (company_id, opportunity_id, target)
);

CREATE TABLE crm_workflows (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  version INTEGER NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('draft', 'published')),
  allow_reentry INTEGER NOT NULL CHECK (allow_reentry IN (0, 1)),
  stop_on_response INTEGER NOT NULL CHECK (stop_on_response IN (0, 1)),
  window_tz TEXT NOT NULL,          -- account zone name, or 'contact'
  window_start_minute INTEGER,
  window_end_minute INTEGER,
  definition_json TEXT NOT NULL,
  definition_sha256 TEXT NOT NULL
);

CREATE TABLE crm_enrollments (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  workflow_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  state TEXT NOT NULL,
  visits INTEGER NOT NULL DEFAULT 0,
  UNIQUE (company_id, workflow_id, contact_id, id)
);

CREATE TABLE crm_step_effects (
  company_id INTEGER NOT NULL,
  enrollment_id INTEGER NOT NULL,
  step_id TEXT NOT NULL,
  effect_key TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (company_id, enrollment_id, step_id, effect_key)
);

CREATE TABLE crm_review_requests (
  company_id INTEGER NOT NULL,
  contact_id INTEGER NOT NULL,
  channel TEXT NOT NULL,
  source_document TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (company_id, contact_id, channel, source_document)
);

CREATE TABLE crm_snapshots (
  id INTEGER PRIMARY KEY,
  company_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  version INTEGER NOT NULL,
  body_sha256 TEXT NOT NULL,
  signature_hex TEXT NOT NULL,
  created_at TEXT NOT NULL,
  UNIQUE (company_id, name, version)
);

CREATE TABLE crm_vendor_aliases (
  company_id INTEGER NOT NULL,
  vendor TEXT NOT NULL,
  vendor_id TEXT NOT NULL,
  contact_id INTEGER NOT NULL,
  PRIMARY KEY (company_id, vendor, vendor_id)
);
```

Reservations stay the table in `slice5.rs` (`company_id`, `asset_id`, `start_ms`, `end_ms`, `CHECK (end_ms > start_ms)`). A calendar host, a room, and a class seat are assets. No second booking table.

`thread_events` stays as it is. Growth events use `source = 'leadconnector'` or `source = 'statera'` and `model = 'crm.contact'`.

Indexes worth adding with the tables, not as a tuning pass: `(company_id, email_lower)`, `(company_id, phone_e164)`, `(company_id, pipeline_id, status)`, `(company_id, workflow_id, contact_id)`.

### 4.4 What this slice will not do when it is implemented

- No funnel compiler, no page builder, no membership site.
- No SMTP daemon and no Listmonk tables.
- No WhatsApp Web session inside the process.
- No `ssn` column, no `gender` column, no float money column.
- No flag that confirms an overlapping booking.
- No workflow action whose kind is `post` or `python`.
- No apply of an unsigned snapshot.
- No use of a HighLevel `monetaryValue` as a journal amount.

## Sources

Official product and API, fetched or opened for this file on 2026-12-07:

1. <https://www.gohighlevel.com/pricing>
2. <https://www.gohighlevel.com/how-much-does-go-high-level-cost>
3. <https://www.gohighlevel.com/dom-bavaro-497?fp_ref=dom-bavaro17>
4. <https://marketplace.gohighlevel.com/docs/intro>
5. <https://marketplace.gohighlevel.com/docs/Authorization/PrivateIntegrationsToken>
6. <https://marketplace.gohighlevel.com/docs/ghl/oauth/get-access-token>
7. <https://marketplace.gohighlevel.com/docs/ghl/oauth/get-location-access-token>
8. <https://marketplace.gohighlevel.com/docs/Authorization/Scopes>
9. <https://marketplace.gohighlevel.com/docs/other/rate-limits>
10. <https://marketplace.gohighlevel.com/docs/ghl/contacts/contacts>
11. <https://marketplace.gohighlevel.com/docs/ghl/contacts/create-contact>
12. <https://marketplace.gohighlevel.com/docs/ghl/contacts/update-contact>
13. <https://marketplace.gohighlevel.com/docs/ghl/opportunities/opportunities>
14. <https://marketplace.gohighlevel.com/docs/ghl/opportunities/create-opportunity>
15. <https://marketplace.gohighlevel.com/docs/ghl/workflows/workflows>
16. <https://marketplace.gohighlevel.com/docs/llms/v3/workflows.md>
17. <https://marketplace.gohighlevel.com/docs/ghl/calendars/calendars>
18. <https://marketplace.gohighlevel.com/docs/ghl/calendars/create-calendar/>
19. <https://marketplace.gohighlevel.com/docs/ghl/calendars/get-slots>
20. <https://marketplace.gohighlevel.com/docs/ghl/calendars/create-appointment.md>
21. <https://marketplace.gohighlevel.com/docs/ghl/calendars/create-block-slot>
22. <https://marketplace.gohighlevel.com/docs/ghl/conversations/get-conversation>
23. <https://marketplace.gohighlevel.com/docs/ghl/conversations/add-an-inbound-message>
24. <https://marketplace.gohighlevel.com/docs/2021-07-28/ghl/conversations/export-messages-by-location/>
25. <https://marketplace.gohighlevel.com/docs/marketplace-modules/ConversationProviders/>
26. <https://marketplace.gohighlevel.com/docs/webhook/WebhookIntegrationGuide/>
27. <https://marketplace.gohighlevel.com/docs/webhook/ProviderOutboundMessage>
28. <https://marketplace.gohighlevel.com/docs/webhook/ContactCreate>
29. <https://marketplace.gohighlevel.com/docs/webhook/ContactDndUpdate>
30. <https://marketplace.gohighlevel.com/docs/webhook/InboundMessage>
31. <https://marketplace.gohighlevel.com/docs/webhook/OpportunityCreate>
32. <https://marketplace.gohighlevel.com/docs/category/webhook>
33. <https://marketplace.gohighlevel.com/docs/llms.txt>
34. <https://help.gohighlevel.com/support/solutions/articles/48000982511-snapshots-overview>
35. <https://help.gohighlevel.com/support/solutions/articles/48000982513-share-snapshots-with-other-agencies->
36. <https://help.gohighlevel.com/support/solutions/articles/155000002852-assets-protected-snapshots-called-ip-protected-earlier->
37. <https://help.gohighlevel.com/support/solutions/articles/48001214849-how-to-use-do-not-disturb-dnd->
38. <https://help.gohighlevel.com/support/solutions/articles/155000003270-workflow-action-dnd-contact>
39. <https://help.gohighlevel.com/support/solutions/articles/48001181714>
40. <https://help.gohighlevel.com/support/solutions/articles/48001202210-how-to-merge-duplicate-contacts-in-highlevel>
41. <https://help.gohighlevel.com/support/solutions/articles/155000006325-how-to-get-customer-consent-or-track-legal-basis-to-process-your-lead-s-or-customer-s-personal-data>
42. <https://help.gohighlevel.com/support/solutions/articles/155000006504-contacts-revamped-list-view-smartlists>
43. <https://help.gohighlevel.com/support/solutions/articles/155000002471>
44. <https://help.gohighlevel.com/support/solutions/articles/155000002294-webhook-action>
45. <https://help.gohighlevel.com/support/solutions/articles/155000003328-action-goal-event>
46. <https://help.gohighlevel.com/support/solutions/articles/155000004050-if-else-workflow-action-appointment-filter-options>
47. <https://help.gohighlevel.com/support/solutions/articles/155000002552>
48. <https://help.gohighlevel.com/support/solutions/articles/155000002677-workflow-trigger-customer-repli>
49. <https://help.gohighlevel.com/support/solutions/articles/155000002673-workflow-trigger-contact-dnd>
50. <https://help.gohighlevel.com/support/solutions/articles/155000003201-messaging-error-code-sms-trigger>
51. <https://help.gohighlevel.com/support/solutions/articles/48001213941-messaging-policy>
52. <https://help.gohighlevel.com/support/solutions/articles/48001239140-where-and-how-to-configure-the-missed-call-text-back-feature>
53. <https://help.gohighlevel.com/support/solutions/articles/155000001485-round-robin-calendars-the-setup-guide>
54. <https://help.gohighlevel.com/support/solutions/articles/155000001484-round-robin-calendars-appointment-distribution-logic>
55. <https://help.gohighlevel.com/support/solutions/articles/155000003557-creating-collective-booking-calendars>
56. <https://help.gohighlevel.com/support/solutions/articles/155000000578-collective-bookings-calendar-overview>
57. <https://help.gohighlevel.com/support/solutions/articles/48001236022-class-booking-calendar-overview>
58. <https://help.gohighlevel.com/support/solutions/articles/155000001314>
59. <https://help.gohighlevel.com/support/solutions/articles/48000980328-how-to-customize-the-review-request-messages-sms-email->
60. <https://help.gohighlevel.com/support/solutions/articles/155000005916-how-to-personalize-review-requests-using-custom-sms-templates>
61. <https://ideas.gohighlevel.com/ad-reporting-and-attribution/p/api-endpoint-to-load-a-snapshot-onto-a-sub-account-enable-trigger-link-workflow>
62. <https://www.reddit.com/r/GoHighLevelDIY/comments/1ycq6gp/contacts_got_the_same_sms_twice_after_a_csv/>

Statera files this spec is bound to: `proof/AgentGate.lean`, `proof/SubscriptionsAndRental.lean`, `proof/Idempotency.lean`, `crates/statera-core/src/connectors.rs`, `crates/statera-store/src/slice2.rs`, `crates/statera-store/src/slice5.rs`, `docs/re/03-studio-subs-payroll-ai.md`.
