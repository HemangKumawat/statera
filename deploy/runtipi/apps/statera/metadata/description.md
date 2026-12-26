# Statera

**Local-first, modular, AI-native Rust operations platform for real organizations.**

Statera runs in a single hardened rootless container (`FROM scratch`, `amd64` + `arm64`) with an embedded SQLite WAL ledger — no separate database container required.

## Highlights

- **Double-Entry Accounting & German Compliance:** SKR03, SKR04, SKR42 (nonprofits / e.V.), and university grant charts, GoBD signed audit trail, DATEV EXTF exports, XRechnung & ZUGFeRD e-invoices, ELSTER reports, and BSI TSE point-of-sale.
- **Modular Workspaces:** 31 toggleable workspace modules, 15 one-click organization profiles (Hospitality, Nonprofits, University Labs, Agencies, Retail, Trades, Manufacturing, Property), and 50 cryptographically signed extension packs.
- **CRM, Calm Inbox & Document Vault:** DSGVO-compliant contact pipelines, calm email screening, and full-text searchable documents.
- **Passkey-Only Security & Encrypted Backups:** First-boot owner Passkey enrollment link printed in container logs (`/enroll/<token>`), TLS 1.3 transport, and self-verifying encrypted backups.

## First Boot

After starting Statera, check the container logs once for the generated `/enroll/<token>` URL and open it over HTTPS (when exposed via Runtipi domain) or `http://localhost:<port>` to register your first Owner Passkey.
