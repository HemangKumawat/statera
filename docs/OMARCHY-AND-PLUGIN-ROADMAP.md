# Statera Extension & Release Roadmap

## Shipped in `v0.12.0`
- **Core Ledger & German Statutory Compliance:** SKR03, SKR04, SKR42, and University Drittmittel charts; DATEV EXTF v700 with strict preflight linter; GoBD Z3 IDEA ZIP; ELSTER UStVA/EÜR XML; XRechnung 3.0 & ZUGFeRD 2.3; Kleinunternehmer § 19 UStG enforcement; Einzweckgutschein (§ 3 Abs. 14) & Mehrzweckgutschein (§ 3 Abs. 15 UStG); BSI TSE + historical DSFinV-K; signed 1-click Steuerberater pack.
- **Modularity & Confinement:** 31 toggleable modules enforced across REST, `/json/2/`, and MCP; 15 one-click organization profiles; 50 cryptographically signed extension packs; fuel-metered, zero-import WASM sandbox; clean orphan-model removal on uninstall.
- **Security, Auth & DR:** Progressive passkey auto-seal; 2-step TOTP enrollment & persistent replay-safe step-up; WebAuthn & TOTP step-up for SEPA, key export, and Remote Desk/IP-KVM; time-boxed break-glass diagnostic leases; signed A/B OTA updates with anti-rollback floor; self-verifying encrypted Disaster Recovery bundles.
- **AI-Native Operations:** Embedded runtime skills (`statera agent skills-link`), `statera commands --json`, live company-scoped `GET /api/v1/agent/manifest.json`, 82-tool MCP server, Calm Mail with Safe Draft single-source-of-truth, and universal raw-data intake.

## Next Milestones
- Expand native i18n coverage beyond navigation and shell controls into full view interiors.
- Community extension registry CI automation for third-party signed `manifest.toml` PRs.
- Expanded local hardware bridge adapters for POS receipt printers, cash drawers, and German AqBanking TAN flows.
