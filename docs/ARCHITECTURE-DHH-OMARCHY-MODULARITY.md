# Statera Modularity Architecture — DHH Majestic Monolith × Omarchy Cartridges

Statera refuses both extremes of enterprise software:
- **No microservices sprawl** (a single 20 MB static Rust binary + embedded SQLite/Postgres WAL, zero orchestration tax, atomic ACID transactions across POS → Inventory → General Ledger).
- **No Odoo runtime XML/Python monkey-patching** (installing or uninstalling a module never mutates core tables, never breaks upgrades, and never orphans financial history).

## The Three-Ring Boundary

### Ring 0 — Core Spine (Always On, Lean-Proved)
- **Module ID:** `core-ledger` (locked `enabled = true`; cannot be disabled).
- **Owns:** Argon2id + WebAuthn + Cedar RBAC, Multi-Company Legal Entities, SKR03/04 Double-Entry Ledger, Open Banking (`CAMT.053`, `SEPA pain.001`), GoBD Auto-Sort Vault, Contacts Spine, `ML-DSA-65` Tamper-Evident Audit Chain, Key-Separated `age1pq1` Backup/Restore.
- **UI Surfaces:** `Overview`, `Accounting & Bank`, `Documents Vault`, `Contacts`, `Modules, Proofs & API`.

### Ring 1 — First-Party Toggleable Modules (Single Binary, Per-Company Activation)
Shipped compiled into the single binary, toggled cleanly per legal entity via SQLite (`company_modules`) with strict DAG dependency validation:

| Module ID | Category | Routes | Depends On |
|---|---|---|---|
| `inbox-crm` | Sales & Comms | `inbox`, `pipeline`, `sign` | `core-ledger` |
| `growth-automation` | Marketing & Agency | `marketing` | `inbox-crm` |
| `hospitality-pos` | Hospitality & Retail | `pos` | `core-ledger` |
| `banquet-events` | Hospitality & Events | `banquet` | `inbox-crm` |
| `inventory-mrp` | Supply & Production | `inventory` | `core-ledger` |
| `projects-field` | Delivery & Trades | `projects` | `core-ledger` |
| `team-hr-de` | HR & German Payroll | `team` | `core-ledger` |
| `compliance-estate` | Governance & Legal | *(Compliance Radar / Leases)* | `core-ledger` |
| `agency-multitenant` | Marketing & Agency | *(Sub-Accounts / Snapshots)* | `growth-automation` |

- **Zero data loss:** Disabling a module hides its UI routes/tiles cleanly while preserving every historical GoBD/ledger entry.
- **1-Click Vertical Profiles:** `hospitality-de`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`, `minimal-books`.

### Ring 2 — Installable / Removable Cartridges (`ML-DSA-65` + Fuel-Metered WASM)
- Stored in `installed_cartridges` + namespaced `x_*` `custom_objects` (never touching Ring-0 tables).
- Ships with built-in installable packs (`fleet-vehicles`, `repairs-workshop`, `haccp-temp-log`, `sommelier-cellar`) plus custom `x_*` cartridge installation via UI or CLI:
  ```bash
  statera module list
  statera module profile agency-crm
  statera module enable hospitality-pos
  statera module disable banquet-events
  statera module install fleet-vehicles
  statera module remove fleet-vehicles
  ```

## Practical Real-World Automation Loops
1. **POS ↔ Live Table `/book` Loop:** Online reservation atomically marks table `Booked` on the floor plan; 1-tap `Seat Guests` sets live headcount; full payment (`Pay Card`/`Pay Cash`) immediately clears table to `Empty` (`status = 'free'`, `guest_count = 0`) and reopens `/book`.
2. **Per-Person (`P1..PN` / `Shared`) Dishes & Smart Split Departure:** Every check line maps to a person, KDS groups tickets by person, and settling one person's items automatically decrements live restaurant headcount when that seat finishes.
3. **KDS Course `Hold` vs `Fire`:** Waitstaff ring Starters + Mains in one trip (`Fire` Starters, `Hold` Mains in KDS amber lane, 1-tap `Fire Now`).
4. **3-Way `Auto-86` Sold-Out Kill-Switch:** Toggling `86` locks ordering on POS handhelds AND automatically badges `AUSVERKAUFT` on Digital Signage TV boards.
5. **GoBD / `KassenSichV` Immutable Storno Audit:** Pre-payment voids log standardized reason codes (`101–105`), actor, seat, and amount into `pos_void_audit` chained to `ML-DSA-65`.
6. **Live Ops Pulse:** Real-time **Labor Cost % (`Personalkostenquote`)** + **Missing-Receipt GoBD Watchdog** flagging unmatched outgoing bank debits before month-end.
