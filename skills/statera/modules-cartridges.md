# Modules, Vertical Profiles & Uploadable Ring-2 Extra Cartridges

## Toggle Ring-1 Modules & Switch Organization Profiles
```bash
statera --db <path> module list
statera --db <path> module profile ngo-verein-de         # 14 profiles: hospitality-de, ghost-kitchen-de, fine-dining-de, ngo-verein-de, ngo-international, seva-hub-aol-de, university-lab-de, agency-crm, retail-pos, services-trades, manufacturing-mrp, property-estate, community-custom, minimal-books
statera --db <path> module enable banquet-events
statera --db <path> module disable delivery-aggregators --cascade
```
MCP equivalent: `statera_modules` (`action: "list" | "toggle" | "profile" | "registry" | "install" | "remove" | "upload_toml"`).

## 50 Signed Cartridges (Verticals + Odoo / StarLight / GoHighLevel / Zenchef / SevaHub / Krishi / Lab Extras)
- Browse/search offline or live registry: `statera cartridges registry --query starlight` (or `odoo`, `gohighlevel`, `zenchef`, `ngo`, `university`).
- Install from GitHub over PQC TLS 1.3: `statera --db <path> module install-url <https://github.com/.../manifest.toml>`
- Upload a local `.toml` file: `statera --db <path> module upload <file.toml>` (or `POST /api/v3/modules/cartridges/upload`)
- Export any pack as portable `.toml`: `GET /api/v3/modules/cartridges/{slug}/manifest.toml`

## Live CRUD Inside Any Installed `x_*` Cartridge Workspace
- Read schema + records: `GET /api/v3/modules/cartridges/{slug}/records` or MCP `statera_query` (`model: "x_hotel.room_folio"`).
- Create / update / delete records: `POST / DELETE /api/v3/modules/cartridges/{slug}/records`, `/json/2/x_*/{create|write|unlink}`, or MCP `statera_mutate_custom`.
