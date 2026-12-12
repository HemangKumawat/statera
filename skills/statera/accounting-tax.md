# Accounting, German Tax & Banking Operations

## Live Inspection (Read-Only)
- Trial balance: MCP `statera_trial_balance` or `POST /json/2/account.move/search_read`
- Bank transactions (`camt.053` / FinTS / AqBanking): MCP `statera_bank_transactions` or `POST /json/2/bank.transaction/search_read`
- GoBD document vault search: MCP `statera_doc_search` (`query`) or `statera_doc_list`

## Per-Company Chart of Accounts Switcher (SKR03 / SKR04 / SKR42 / Drittmittel)
- Endpoint: `POST /api/v3/accounts/chart-preset` with `{"preset": "de_skr03" | "de_skr04" | "de_skr42" | "de_uni_drittmittel"}`
- Always confirm SKR03 vs SKR04 with the company's Steuerberater before statutory cutover.

## 1-Click Cryptographically Signed Steuerberater Sign-Off Pack
- Endpoint: `GET /api/v3/tax/steuerberater-pack.zip` (requires `Owner` or `TaxAdvisor` role; returns `X-Statera-SHA3-256` and `X-Statera-ML-DSA-65-Signature` headers)
- Bundles 6 audit files: `01_STEUERBERATER_PRUEFPROTOKOLL.pdf`, `02_DATEV_EXTF_Buchungsstapel.csv`, `03_SuSa_Summen_und_Saldenliste.csv`, `04_ELSTER_UStVA.xml`, `05_GoBD_Z3_IDEA.zip`, `06_VERIFY_MANIFEST.json`.

## Posting Journal Moves Safely
1. Call MCP `statera_post_move` with `simulate_only: true` and a deterministic `idempotency_key`.
2. Verify `balanced == true` and `debit == credit`.
3. Only commit (`simulate_only: false`) within `max_auto_commit_minor` or with a human-minted `stepup_token`.
