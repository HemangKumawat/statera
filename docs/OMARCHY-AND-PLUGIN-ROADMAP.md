# Statera Roadmap — Omarchy Server Integration & The Odoo Plugin Bridge (`Pons`)

Grounded directly in:
- **Official Omarchy Server Plan** (`omacom/omarchy/plans/server.md` — headless edition, subtraction-first, SSH key-only + Tailscale, BBS terminal front door themed from `themes/*/colors.toml`, `omarchy-edition-server` gating, Snapper pre-update snapshots, `omarchy-backup` + `omarchy-dots`, lingering user services, strict non-interactive SSH safety).
- **My Own Data Center (`MyOwnDataCenter/Server`)** — browser/phone home-server cockpit on Omarchy with a ~580-app rootless Podman App Store behind Tailscale / MODC SSO sign-in.
- **Odoo 20.0 Community Plugin Anatomy** (`671` manifests: `240` declarative `l10n_*` packs + `416` functional addons + thousands of OCA community modules).

---

## Part 1: Native Omarchy Server Integration Roadmap

Statera integrates cleanly with **both** official Omarchy Server (terminal-first) and My Own Data Center (browser/App-Store) without ever creating a fork or violating Omarchy's minimalism:

### Stage OS-1 — First-Class Static Service & Non-Interactive Safety (Ships with Slice S1)
- **Single static musl binary** (`/usr/local/bin/statera` or `~/.local/bin/statera`), zero Python/Node/JVM runtime on the server.
- **Lingering `systemd --user` units** (`statera.service` + `statera-backup.timer`) matching Omarchy Server's user-service model (starts on boot without interactive login).
- **Strict non-interactive SSH contract:** `ssh mybox statera verify --json` and `ssh mybox statera mcp` return pure structured JSON/stdio with zero ANSI banners, honoring `plans/server.md`'s critical greeting guard so scripts and AI agents never break.
- **Zero extra exposed ports by default:** binds strictly to `127.0.0.1` + Unix socket; exposed externally only via **Tailscale Serve** or Omarchy's optional **Caddy** reverse proxy enforcing `X25519MLKEM768` TLS 1.3.

### Stage OS-2 — Native Omarchy Server "BBS Door" & Theme Bridge (Ships with Slice S2)
- **One-key BBS door in `omarchy-server-menu`:** `[E] Statera ERP` launches a crisp, fast full-screen terminal door (live trial balance, today's invoices/bookings, Lean self-proof status `statera verify`, pending AI agent approval queue, `age1pq1` backup age) and returns cleanly to `omarchy-server-menu` on exit (`[Q]`).
- **Live `colors.toml` theming + `TERM=linux` ASCII fallback:** Reads `~/.config/omarchy/current/theme/colors.toml` automatically (restyling live on `omarchy-theme-set`) and degrades cleanly to 16-color ASCII on bare consoles.
- **Edition-aware (`omarchy-edition-server`):** Skips desktop GUI (`Rune`) installation on headless server installs while keeping the CLI, BBS door, MCP server, and optional web UI identical; pairs natively with **`omarchy-dots`** (`~/.config/statera/statera.toml`) and **`omarchy-backup`** (`age1pq1`-encrypted single-file SQLite/Turso snapshots + Snapper pre-migration hooks).

### Stage OS-3 — One-Tap Omarchy App Store & Multi-Machine Fleet Mesh (Ships with Slice S3–S4)
- **My Own Data Center (`MyOwnDataCenter/Server`) App Store Package:** Rootless Podman Compose manifest declaring minimal permissions (data volume + localhost port behind Tailscale/MODC sign-in) for 1-tap install on any Omarchy home/business server.
- **Desktop ↔ Server ↔ Edge POS Mesh:**
  - Headless **Omarchy Server** hosts the canonical `Statera` company vault + Postgres/Turso primary + `statera mcp` endpoint over Tailscale.
  - **Omarchy Laptop / Workstation** connects over Tailscale using the native **`Rune`** desktop client (themed from local `colors.toml`) or local agents (`Antigravity`, `Claude`, `Grok`, `Cursor`) via `statera mcp`.
  - **Edge POS / Raspberry Pi / Tablet** runs the exact same static `Statera` binary offline-first and syncs `ML-DSA-65`-signed ledger/stock deltas back to Omarchy Server whenever online.

---

## Part 2: Odoo Community Plugin Compatibility & Native Rust Conversion (`Pons`)

**Name of the Compatibility Bridge & Conversion Engine:** **`Pons`** (`statera-pons`, Latin for *bridge* — pairs naturally with *Statera*, verified available on `crates.io`).

Why a separate bridge plugin beats bundling Python into Statera:
- **Statera Core stays 100% pure Rust + Lean 4 + `MIT OR Apache-2.0`** (~20 MB binary, zero Python, zero LGPL taint).
- Users who need legacy Odoo Community or OCA modules install **`Pons`** as a normal optional plugin (`statera plugin install pons`).

### Three-Tier Ecosystem Migration Strategy ("Proton / Rosetta 2 for Odoo")

```mermaid
flowchart LR
    A["Odoo Community / OCA Plugin\n(671 core + ~4,000 OCA addons)"] --> B{"Plugin Anatomy"}
    B -->|"Tier 1: ~36% l10n_* + Data/View Packs"| C["Static Pack Compiler\n(statera pons pack)\nZero Python · Signed TOML/CSV"]
    B -->|"Tier 2: Imperative Python Addons\n(Immediate Compatibility)"| D["Pons Runtime Bridge Plugin\nSandboxed Python Shim → Statera RPC\nNo Raw SQL · Lean-Gated Kernel"]
    D -->|"Tier 3: Funded Conversion Factory\n(statera pons port)"| E["Native Rust / WASM Statera Plugin\nrust-anything Parity Gate +\nLean 4 Proof + Trivy 0"]
    C --> F["Statera Lean-Verified Core Kernel"]
    D --> F
    E --> F
```

#### Tier 1 — Deterministic Static Pack Compiler (`statera pons pack`, Zero Python)
- Parses declarative Odoo/OCA module metadata (`__manifest__.py`, `data/*.csv`, `data/*.xml`, `security/ir.access.csv`, simple custom fields and views).
- Compiles them directly into **ML-DSA-65-signed native Statera data packs** (TOML/CSV), verified at load time by `proof/ExtensionSafety.lean`.
- **Instant payoff:** Unlocks all **240 country localizations (`l10n_*`)**—starting with German `l10n_de` (`SKR03`/`SKR04`, VAT groups, fiscal positions)—plus hundreds of declarative OCA addons at full native Rust speed with zero Python!

#### Tier 2 — `Pons` Runtime Translation Bridge (Itself Just a Statera Plugin)
- Runs as an **isolated, capability-sandboxed sidecar/WASI plugin** implementing an Odoo-compatible API shim (`models.Model`, `fields.*`, `env['...']`, `Domain`, `@api.depends`, controller hooks) translated directly onto **Statera's typed kernel RPC**.
- **Lean-Proved Containment (`proof/BridgeSafety.lean`):**
  - `Pons` has **zero raw SQL access**, **zero direct file-system write access**, and **zero ability to disable PQC or alter posted records**.
  - Every write initiated by a legacy Python Odoo plugin passes through Statera's **exact same** `Ledger.lean`, `Inventory.lean`, `SecurityPqc.lean`, and `AgentGate.lean` kernel gates—so an old Odoo addon *literally cannot* unbalance the books, leak another company's rows, or forge the audit chain.
  - Because `Pons` communicates over a clean IPC/RPC boundary and is installed separately by the user, Statera Core remains cleanly `MIT OR Apache-2.0` while supporting LGPL Community/OCA addons cleanly.

#### Tier 3 — Funded Native Rust/WASM Conversion Factory (`statera pons port`)
Once funded (Sovereign Tech Fund / NLnet / Mozilla Fellowship / commercial sponsors), we systematically graduate the top Odoo Community & OCA addons from Tier 2 (`Pons` bridge) into **100% native, Lean-verified Rust/WASM Statera plugins**:
1. **Behavioral Capture (`rust-anything record`):** Execute the original Odoo/OCA addon's test suite + real workflows against an isolated Odoo Community container to capture exact input/output, accounting, and stock traces.
2. **Formal Spec Generation (`Lean 4`):** Emit the module's workflow/invariant spec (`proof/<Addon>.lean`, `0 sorryAx`).
3. **Clean-Room Rust/WASM Synthesis:** Implement the plugin in safe Rust compiled to a **WASM Component (WIT)** (or workspace crate for core pillars), signed with `ML-DSA-65`.
4. **Automated Admission Gate:** Admit to the official Statera Plugin Registry only when:
   - `rust-anything gate` proves 100% behavioral parity on all recorded cases,
   - `proof/check.sh` passes with `0 sorryAx` and `0` warnings,
   - `Trivy` + `osv-scanner` report `0` critical/high vulnerabilities.

Over time, `Pons` gracefully handles the long tail of niche legacy addons while the entire top tier of the Odoo Community ecosystem becomes **blazing-fast, formally verified, post-quantum native Rust**.
