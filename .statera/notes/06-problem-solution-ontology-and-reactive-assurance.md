# Operator Note 06 — Problem → Solution Ontology, Assurance Gates & Reactive Interfaces

> **Weight:** Conceptual north-star (low prescription, high understanding). Do not bolt on heavy frameworks — let Statera's own modular architecture, agent authorization guard, `agent_notes`, extensions, and adaptive UI absorb these principles natively where they genuinely reduce friction.

---

## 1. The Whole Concept (Why This Exists Beyond Any Single App)

Most business software, public institutions, and websites fail humans and AI for the same reason: **they bury "which problem requires which solution" inside menus, PDFs, opaque rules, and disconnected silos.** Bureaucracy thrives on that opacity — people cannot see what something is, which exact rule or tool fits their niche case, what traps lie ahead, or how institutions connect.

Across organizations, nonprofits, research labs, and small businesses running Statera, the same unifying principle applies:

> **Build an open, living, AI-runnable Problem → Solution & Dependency Ontology — mapping what things are, every viable solution to a problem, which exact niche each solution wins, how alternatives concretely differ, what dependencies/traps connect them, and how a human or AI can act immediately.**

In Statera, an organization owner should never have to decode dozens of disconnected CRM menus and hundreds of opaque accounting screens to run a venue, nonprofit, research lab, agency, or trade shop. Statera should *understand* the organization's problem space, route cleanly to the right module, bank rail, or compliance workflow, make cross-institution dependencies transparent (POS TSE ↔ SKR03/04/42 ↔ FinTS/EBICS ↔ DATEV ↔ ELSTER ↔ DSGVO), and **adapt calmly as new operational realities emerge.**

---

## 2. Five First-Principles Invariants (Derive Implementation From These)

1. **Map Interfaces, Contrasts & Dependencies — Not a World Simulator**
   - Do not try to model every possible behavior in advance.
   - Capture the four pieces that eliminate guesswork: **(a) Canonical identity**, **(b) Peer diffs & niche regimes** (*when Solution B beats Solution A*), **(c) Grounded traps & legal/operational dependencies**, and **(d) Runnable interaction + verification receipt**.

2. **Pareto Niche Retention (Zero Bloat, Zero Premature Deletion)**
   - Never collapse a rich domain into one dumb generic tool — real organizations live in niches (e.g., 19% dine-in vs. 7% takeaway VAT, SKR42 nonprofit 4-sphere funds vs. SKR03 commerce, Minijob caps vs. full-time payroll, banquet half-open reservations vs. retail POS, FinTS vs. EBICS bank drivers).
   - Keep every specialist sitting on the **Pareto frontier** (wins at least one genuine sub-task). Quarantine or hide everything strictly dominated or obsolete — with an explicit redirect so neither users nor agents resurrect dead paths.

3. **3-Band Assurance Gate (Proportional Autonomy Inside Core Conservation Laws)**
   - Every routing choice, newly emerging pattern, or proposed rule carries a measurable **assurance score** (and tight ambiguity margins between competing options *never* count as high assurance):
     - **High assurance (`AUTO`):** Clear, unambiguous, verified pattern → act/route/prepare autonomously without bothering the human.
     - **Medium / low assurance (`PROMPT`):** Novel edge case, overlapping rule/extension, ambiguous classification, or newly drifted behavior → **pause and ask for crisp, 1-click feedback right where the edge case is born** (never silently guess or homogenize!).
     - **Noise (`IGNORE`):** Throwaway scratch / trivial events → stay silent; never nag.
   - **Statera Core Safety Floor (absolute):** Assurance scales *routing, drafting, classification, reconciliation prep, and rule-learning*. It **never** silently bypasses ledger conservation invariants, posted accounting immutability, SEPA payment approval, or DSGVO outbound consent (`05-agent-safety-envelope.md`).

4. **Reactive Interfaces & Reactive Applications (How Humans Co-Evolve With AI)**
   - Users should not have to open settings pages, read manuals, or write config files to teach an AI-native workspace how their organization works.
   - When the Assurance Gate drops into `PROMPT`, the interface itself should **react** — surfacing a minimal, context-anchored interactive decision card right inside the live workspace (e.g., *Approve & Learn Rule · Keep as Niche · One-Off Only · Quarantine/Reject*).
   - **One interaction closes two loops at once:** it resolves the immediate operational task *and* promotes a clean, reversible, tenant-scoped rule (recorded in the tamper-evident audit chain) so the system handles that exact niche autonomously next time.

5. **Consume-Side Self-Healing & The 95/5 Flywheel**
   - Static maps rot the day a bank changes an endpoint, a tax rule shifts, or a vendor alters invoice format.
   - **Using a rule or connector IS testing it:** clean executions mark it `VERIFIED`; repeated failures or mismatches flip it to `DRIFTED`, automatically fall back to a healthy sibling where safe, and surface a concrete repair card instead of failing darkly.
   - AI handles ~95% of extraction, drafting, pattern-spotting, and drift sensing; workspace owners and domain systematizers own the decisive ~5% (edge cases, policy intent, niche distinctions, and final approval).

---

## 3. Native Reference Inside Statera

Statera ships a built-in, formally verified implementation of this loop right inside the binary:
- **Decision Inbox** (`Now / Glance / Quiet` lanes, pre-click consequence gates, and inspectable taste rules that quarantine cleanly on drift)
- **Raw-Data Intake Queue** (confidence-gated document & mailbox classification with 1-click approve, entity reassignment, or correction)
- **Adaptive Surfaces & Declarative Workflows** (per-workspace Bento layouts and human-editable `*.toml` recipes bounded by core invariants)

---

## 4. Open Design Horizon for Statera Agents (Figure Out Natively)

Rather than imposing fixed endpoints, let future Statera sessions apply this concept naturally wherever it unlocks real leverage:
- **Intent → Module / Workflow Routing:** Let owners describe a real operational problem and route cleanly across modules, extensions, bank drivers, and connectors — explaining *why* that niche path applies and what legal/tax traps it guards.
- **Self-Adapting Tenant Ontology:** When a new vendor, VAT edge case, CRM lead objection, or seasonal workflow appears, let Statera draft a candidate rule and surface a 1-click reactive card inside the live workspace (or alongside `agent_notes` / `ink.js`) so the organization literally *teaches* its workspace by using it.
- **Bureaucracy-Killing Dependency Maps:** Expose live, human-readable causal chains across compliance boundaries (POS Z-close → GoBD vault → SKR03/04/42 GL → DATEV export → ELSTER VAT; Lead opt-in → DSGVO consent → attribution → Posted-Cash ROAS) so nothing is a black box.
- **Drift-Aware Connectors:** Treat bank drivers, webhook connectors, and BYO-AI backends as live affordances that self-verify on real runs and surface crisp reactive repair prompts the moment an external API drifts.
