# Hospitality POS, Reservations, Delivery & Banquet Operations

## Restaurant Floor, KDS, Auto-86 & GoBD Storno
- Live POS & TSE status: MCP `statera_pos_status` or `statera_query` (`model: "pos.table"` / `"pos.menu_item"`).
- Auto-86 sold-out lock (syncs across floor + delivery menus): `POST /api/v2/menu/{id}/availability` with `{"sold_out": true, "portions_left": 0}`.
- Immutable GoBD / KassenSichV Storno void: `POST /api/v2/pos/tables/{id}/void-item` with `{"item_index": 0, "reason_code": "guest_cancel", "reason_text": "..."}` — never delete order lines silently.

## Zenchef-Grade Table Reservations & Waitlist
- Query reservations: `statera_query` (`model: "zenchef.reservation"`).
- External Zenchef / Reserve-with-Google sync: `POST /api/v3/zenchef/external-sync` (idempotent; enforces half-open `[start, end)` overlap guard from `specifications/interval_booking.toml`).

## Delivery Aggregators (Lieferando · Wolt · Uber Eats · Direct /order)
- Query incoming delivery orders: `statera_query` (`model: "delivery.order"`).
- Pause/resume platform store or sync Auto-86 via `/api/v3/delivery/*` (see `statera agent manifest` for active company routes).

## StarLight Banquet Gantt, 3-Mode Quotes & BEO
- Query hall bookings: `statera_query` (`model: "banquet.booking"`).
- Branded DIN 5008 Quote PDF (`ZUGFeRD 2.3 + GiroCode QR`) supports `itemized`, `package`, and `subtotal_only` display modes.
