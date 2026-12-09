# Mini-Note 04 — Executable Invariants & Ground-Truth Facts

Never trust memory or prose over an executable check. Before shipping any change, every fact below must hold:

| Fact | Proving Command | Expected |
|---|---|---|
| Zero clippy warnings | `cargo clippy --workspace --all-targets -- -D warnings` | Exit `0` |
| All tests green | `cargo test --workspace` | `0 failed` |
| File size budget (`<= 500 LOC`) | `wc -l crates/**/*.rs ui/app/src/**/*.ts*` | Max `<= 500` |
| i18n parity (`EN/DE/HI/AR`) | `node scripts/i18n_check.mjs` | `PASS (0 errors)` |
| Ledger & `ML-DSA-65` chain | `statera --db <db> verify` | `PASS` |
| System health & agent notes | `statera --db <db> doctor` | `"ok": true` |
| Signed cartridges valid | `statera cartridges verify --dir cartridges` | `"all_valid": true` |
| Live UI zero app errors | Real Chrome CDP console + screenshot visual check | `0` app errors |
