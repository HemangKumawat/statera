# MEMO — Statera (`hospitality-de` v1.0)

1. **What it is:** A single-binary Rust + SQLite + Lean 4 hospitality ERP, POS/KDS, GoBD accounting, and direct booking/inbox monolith (`statera`) built on the 37signals `ONCE` model (pay once, self-host, zero per-seat SaaS tax) and Omarchy turnkey craft.
2. **Who it is for (1 named human):** An independent German restaurant / multi-venue hospitality owner (like Barjinder Sodhi running 1–6 venues) paying €800–€1,500/mo across Odoo + Zenchef + POS + KDS + DATEV/GoBD glue who wants one calm, owned, audit-proof binary.
3. **What it is NOT (for v1.0):**
   - NOT a GoHighLevel marketing-agency multi-tenant clone, NOT manufacturing MRP, NOT property management (those stay hidden/frozen behind Ring-2 until hospitality-de wins).
   - NOT a cold-boot FIDO2 wall: starts in **Open-Kitchen Mode** (`statera demo`) and **automatically seals to Passkey-Only** the exact instant the first Master/Chef/Owner passkey is registered (`effectivePasskeyOnly`, kernel-proved in Lean 4).
   - NOT an autonomous AI chatbot quoting fake menu prices or sending unreviewed emails.
4. **How AI stays useful here:** Bounded by `AgentGate.lean`, `/w.js` and staff inbox AI draft replies and summarize daily floor/booking gaps strictly against grounded menu/room prices and allergen tables, never fabricating UWG consent or sending unapproved quotes.
5. **Done for v1.0 / Smallest proof:** Prebuilt static musl release + Podman Quadlet (zero on-target Rust/Node build); `statera demo` opens a live pre-seeded Berlin restaurant in `<3 s`; Lean 4 `PasskeyAndHospitality.lean` (16 theorems) + `cargo test` green; 25-row German hospitality eval passing; 1 real restaurant runs live.
