# The Statera Doctrine

Statera is built on one physical principle: **an organization is a set of conservation laws and state machines.**

## Core Design Principles
1. **Rigid Verified Core, Fluid Modular Extensions:** Double-entry balance, VAT conservation, posted-record immutability, inventory mass equality, reservation overlap prevention, and consent gates live in a formally verified `#![forbid(unsafe_code)]` Rust core. Organization-specific models (`x_*`), bank drivers, service connectors, and declarative `*.toml` workflows stay strictly isolated outside the core.
2. **One Binary, Zero SaaS Seat Tax:** SQLite WAL by default (one portable database file with encrypted backups and optional PostgreSQL `SERIALIZABLE` scaling), zero runtime dependency sprawl, and clean rootless container packaging.
3. **Calm, Transparent Software:** Plain human language in every interface, explicit user consent checkboxes for every safety/legal/release gate, zero silent failures, and Safe Draft Mode by default for outbound email and AI assistance.
4. **AI-Native Without Recklessness:** Every capability is self-describing (`statera commands --json`, `/api/v1/agent/manifest.json`, MCP), scoped to the active company and enabled modules, and strictly draft-only for external communications and financial mutations.
5. **Local-First Sovereignty:** Export everything anytime in open standards (`DATEV EXTF`, `GoBD Z3`, `ELSTER XML`, `XRechnung`, `ZUGFeRD`, `CSV`, `SQLite`, `iCalendar`) with cryptographic integrity proofs and verified disaster recovery.
