# 10-Minute Migration Guide: From SaaS Table-Booking Portals to Statera

Replace per-cover SaaS reservation fees with Statera's zero-commission `/book` page, embeddable `/reserve.js` widget, table-combination engine, waitlist auto-fill, and guest CRM — keeping every upcoming reservation and regular guest intact.

---

## 10-Minute Timeline

| Window | Step | Goal |
|---|---|---|
| **Min 0–2** | Enable hospitality profile & verify table inventory | Apply `hospitality-starter` (or `hospitality-de` / `fine-dining-de`) and enter your dining rooms, table numbers, and seat capacities. |
| **Min 2–5** | Export guest list (`.xlsx` or `.csv`) + upcoming reservations from your SaaS portal | Download guest contacts (including allergy/VIP notes and opt-out flags) and future bookings for the next 90 days. |
| **Min 5–8** | Import guests via native Excel/CSV importer & load upcoming bookings | Ingest contacts cleanly without auto-granting illegal cold marketing consent; register upcoming reservations into Statera's half-open `[start, end)` calendar. |
| **Min 8–10** | Swap website embed script to `/reserve.js` & verify live test booking | Point your website "Reserve a Table" button to `https://ops.example.de/book` (or embed `/reserve.js`), complete one test reservation, and confirm zero overlap conflicts. |

---

## Field Mapping Table

| SaaS Booking Portal Column | Statera Target | Notes |
|---|---|---|
| `Guest Name` / `Gast` / `Full Name` | `crm_contacts.name` | Auto-matched by `.xlsx` importer headers (`name`, `kontakt`, `kunde`, `guest`). |
| `Email` / `E-Mail` | `crm_contacts.email_lower` | Normalized lowercase; deduplicated per company on upsert. |
| `Phone` / `Mobil` / `Telefon` | `crm_contacts.phone_e164` | Normalize to E.164 (`+49...`) before upload for clean WhatsApp/SMS links. |
| `Opt-In` / `Marketing Consent` | **Not auto-granted on CSV/XLSX import** | By German `§ 7 UWG` & `Art. 7 DSGVO`, imported contacts start with no promotional consent until verified. |
| `Unsubscribed` / `Blacklist` / `No-Show Block` | `global_dnd = true` + contact tags | Preserve opt-outs and VIP/allergy notes via CRM JSON import or contact metadata. |
| `Reservation Start` / `Duration` / `Party Size` | `reservations` (`[start_ms, end_ms)`, `guests`, `table_id`) | Half-open intervals prevent double-booking while permitting back-to-back seatings (`18:00–20:00` followed by `20:00–22:00`). |
| `Service Shift` (Lunch / Dinner / Seating Cap) | `reservations-host` pacing shifts | Configure max covers per 15-minute slot and 2-table combinations for larger parties. |

---

## Staging Dry-Run & Import Commands

### Step 1: Activate the Clean Restaurant Profile
```bash
# Clean restaurant starter (Core Ledger + Inbox/CRM + POS + Table Reservations + Banquet)
statera --db ./venue.db module profile hospitality-starter
```

### Step 2: Import Guest List (Native `.xlsx` or `.csv` — Safe Against Formula Injection)
Using Statera's native Excel importer (up to 10 MiB / 5,000 rows per sheet; columns auto-detected in DE or EN):

```bash
# Test against a staging server first with an unscoped Owner/Manager bearer token or browser session:
curl -fsS -X POST "https://ops.example.de/api/v3/import/contacts.xlsx" \
  -H "Authorization: Bearer ${STATERA_API_TOKEN}" \
  -H "Content-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" \
  --data-binary "@./portal-guests-export.xlsx"
```

Or import a UTF-8 CSV (`name,email,phone,venue`):
```bash
jq -Rs '{ csv_text: . }' ./portal-guests.csv \
  | curl -fsS -X POST "https://ops.example.de/api/v2/contacts/import-csv" \
      -H "Authorization: Bearer ${STATERA_API_TOKEN}" \
      -H "Content-Type: application/json" \
      --data-binary @-
```

### Step 3: Stage Upcoming Reservations & Swap the Widget
- Enter or script upcoming confirmed reservations via the Host Desk UI or `/json/2/` API (`POST /api/v2/pos/reservations`) using your real table IDs and local `Europe/Berlin` timestamps.
- Replace your old third-party booking iframe on your restaurant website with Statera's zero-commission widget:
  ```html
  <script src="https://ops.example.de/reserve.js" defer></script>
  ```
- Keep your old portal set to "manual request only" (or closed for new dates after cutover day) for 7 days while existing confirmation links wind down.

---

## Top 3 Migration Traps (and How to Avoid Them)

1. **Double-Booked Transition Weekend:** Leaving online booking open simultaneously on the old portal and Statera during cutover causes instant table collisions. Pick a quiet morning (e.g. Monday 09:00), pause new dates on the old portal first, migrate the next 90 days of reservations, then publish Statera's `/book` link.
2. **Importing Unverified Marketing Opt-Ins:** SaaS portals often bundle transactional booking confirmations with promotional newsletters under vague checkboxes. Statera intentionally refuses to auto-grant promotional consent on raw CSV/XLSX imports — re-confirm newsletter opt-in cleanly via Double-Opt-In to stay compliant with German `§ 7 UWG`.
3. **Forgetting External Discovery Links (Google Maps / Instagram / Website Footer):** Guests still click old "Reserve a Table" buttons cached on Google Business Profile and Instagram bios. Update your Google Business Profile booking link and social bios the exact same morning you switch your website widget.
