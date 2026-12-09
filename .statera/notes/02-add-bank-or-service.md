# Mini-Note 02 — Add or Swap Any Bank or Service Mini-Module

## Add a New German Bank (`cartridges/banks/<slug>/bank.toml`)
1. Look up the bank's **published** FinTS 3.0 PIN/TAN URL or EBICS 3.0 `H005` Host-ID & URL (never guess endpoints).
2. Create `cartridges/banks/<slug>/bank.toml` (HTTPS-only; non-private host) and register its BLZ/BIC pattern in `crates/statera-core/src/bank_drivers.rs` (`detect_german_bank_from_iban` + `builtin_german_bank_drivers`).
3. Verify: `cargo test -p statera-core bank_drivers` and test `GET /api/v3/banks/detect-iban?iban=...`.
4. To publish for GitHub auto-download: push `cartridges/banks/<slug>/bank.toml` (+ optional `bank.toml.sig` signed with `ML-DSA-65`) to your repo's `main` branch.

## Add a New Service or BYO-AI Connector (`cartridges/services/<slug>/service.toml`)
1. Create `cartridges/services/<slug>/service.toml` with `category` (`ai_cli`, `ai_local`, `ai_api`, `payments`, `tse`, `messaging`, `calendar`) and `auth_mode` (`cli_login`, `api_key`, `local_no_auth`, `smtp_credentials`, `usb_hardware`).
2. Add it to `builtin_service_connectors()` in `crates/statera-core/src/service_connectors.rs`.
3. Never store API keys in SQLite: save secrets via `save_connector_secret_0600` into `<vault_dir>/connector_secrets.json` (`0600`).
4. For CLI-based AI providers (`ai_cli`), invoke ONLY bare executable names (`Command::new(&bin).args(...)`, zero shell interpolation, bounded timeout).
