# AI Contribution Policy

Statera is an AI-native workspace, and we welcome thoughtful AI-assisted development. At the same time, maintainer review bandwidth is finite and Statera handles real money, tax filings, and legal records. This policy sets clear, pragmatic expectations inspired by leading Rust and systems projects.

---

## Core Principle: Human Accountability

**You are personally responsible for every line you submit**, whether you typed it by hand, paired with a coding assistant, or generated boilerplate with an LLM.

### What Is Welcome
- Using AI tools to explore the codebase, draft code, write tests, refactor, or translate documentation — provided **you** read, understand, test, and verify every single line before submitting.
- Disclosing substantial AI assistance briefly in the PR description (for example: *"Drafted tests with an AI assistant; manually reviewed and verified against live SQLite and DATEV linter."*).

### What Is Not Accepted
1. **Autonomous or unreviewed bot PRs:** Drive-by pull requests opened automatically by bots or unverified agent loops will be closed without review.
2. **Code you cannot explain:** If a reviewer asks why a change handles an edge case, locks a transaction, or updates a schema constraint, the contributor must be able to answer directly in their own words.
3. **AI-generated issue/PR essays:** Write your issue reports, PR descriptions, and review replies yourself — concise, plain language beats walls of synthetic prose.
4. **Fabricated test results or citations:** Never claim a command, formal proof check, or statutory reference passed unless you actually ran or verified it yourself.
5. **Unattributed third-party code or incompatible licenses:** Do not submit AI output copied from copyleft or proprietary sources. Every contribution to Statera must be eligible for dual licensing under `MIT OR Apache-2.0`.

---

## High-Scrutiny Areas (Extra Human Verification Required)

Changes touching the following areas require explicit human reasoning and real test evidence in the PR:

- **Accounting, VAT & German Statutory Exports:** Double-entry posting rules, lock dates, `DATEV EXTF`, `GoBD Z3`, `ELSTER`, `XRechnung`/`ZUGFeRD`, and `BSI TSE` / `DSFinV-K`.
- **Security, Auth & Cryptography:** Passkey WebAuthn, TOTP step-up, CSRF/Origin checks, role policy enforcement, egress SSRF guards, backup encryption, and signature verification.
- **Formal Specifications & Proofs:** Anything under `specifications/` or `proof/` must pass `bash proof/check.sh` and `statera verify --oracle proof` with zero unproven axioms.
- **External Directories & Registries:** Never submit AI-generated PRs or metadata on Statera's behalf to third-party community directories (such as `awesome-selfhosted`, which strictly bans AI-authored submissions).

---

## Maintainer Enforcement

Maintainers may close PRs that show clear signs of unreviewed machine output (hallucinated APIs, unrelated churn, failing honesty/Clippy gates, or inability to discuss the diff). Repeated unreviewed submissions may result in a repository block.

When in doubt: keep the diff small, run the full local check suite from [CONTRIBUTING.md](CONTRIBUTING.md), and explain the change in three plain sentences.
