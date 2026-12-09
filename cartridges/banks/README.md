# Statera German Bank Mini-Modules (`bank-driver/1`)

Each folder contains a declarative `bank.toml` mini-module (and optional `ML-DSA-65` `.sig`).
When a user selects a bank or pastes any German IBAN in Statera (**Accounting & Bank → Bank Drivers (DE)**),
Statera auto-detects the 8-digit BLZ, optionally auto-downloads the latest `bank.toml` from GitHub,
validates HTTPS-only non-private endpoints + optional `ML-DSA-65` signature, and binds the live FinTS 3.0 / EBICS 3.0 / PSD2 rail.

- **Tier-1 Ready:** `de-sparkasse-berlin`, `de-commerzbank`, `de-sparkasse-de`
- **Major DE Banks & Fintechs:** Volksbank/Atruvia, Deutsche Bank, Postbank, DKB, ING, HypoVereinsbank, GLS, Qonto, Finom, N26
- **Universal Catch-All:** `de-universal-fints-ebics` (any of Germany's 1,300+ BLZs)
