# Statera Public Launch Playbook (`v0.16.0`)

A calm, zero-hype launch plan grounded in real measured numbers (`~40 MB` static binary, `0` CVEs, `527` machine-checked theorems, `$0/seat`, German `DATEV`/`GoBD`/`KassenSichV` readiness).

> **Voice Rule:** Lead with concrete artifacts, honest trade-offs, and live commands anyone can verify in 60 seconds. Never use inflated marketing claims or compare negatively against named commercial products.

---

## 1. Launch Channel Drafts

### A. Show HN (Sharp Technical Wedge)
- **Title (<= 80 chars):**
  `Show HN: Statera – Single-binary Rust accounting & ops OS with 527 formal proofs`
- **Maker Comment #1 (Post immediately after submitting):**
  > Hi HN,
  >
  > I built **Statera** (`MIT OR Apache-2.0`) after watching small German restaurants, nonprofits (`e.V.`), and university research labs struggle with fragile multi-service ERP stacks and per-seat SaaS fees just to stay compliant with double-entry accounting, `DATEV`, `GoBD`, and `XRechnung`.
  >
  > **What it actually is:**
  > - One stripped static Rust binary (~40 MB, `#![forbid(unsafe_code)]`, every source file <= 500 LOC) + embedded React 19 SPA + SQLite WAL (optional PostgreSQL 16 `SERIALIZABLE` parity).
  > - Rootless multi-arch `FROM scratch` container (`linux/amd64` + `linux/arm64`, UID `1000:1000`, 0 CVEs gated by Trivy before push).
  > - **527 machine-checked theorems** across 55 proof modules (`bash proof/check.sh`, 594 differential test vectors against the compiled Rust binary) covering double-entry balance, EN 16931 VAT conservation, monotonic lock dates, FIFO/AVCO stock equality, non-overlapping bookings, and role-policy decisions.
  > - Modular by design: 1 always-on Core Spine + 30 toggleable modules (defaulting mostly off) + 15 starter profiles + 50 signed `x_*` extension packs so a university lab or nonprofit never sees restaurant POS screens.
  >
  > **Honest limitations today:**
  > - Local German FinTS/SEPA banking and direct ELSTER ERiC transmission rely on optional loopback Python sidecars (`aqbanking-cli` / ERiC CLI) to keep copyleft/proprietary blobs out of the MIT/Apache core.
  > - The CCTV/Wi-Fi, hardware IP-KVM, and Science Lab modules are working compliance registries & audit ledgers today; direct hardware sensor/camera bridges are planned next.
  >
  > You can test it locally in 3 seconds with `statera demo --port 8080` or read the Steuerberater compliance pack (including a validated DATEV EXTF v700 SKR03 test file) under `docs/compliance-de/`.
  >
  > Happy to answer questions on the formal proof workflow, single-binary Rust + SQLite tradeoffs, or German tax engineering!

### B. `r/selfhosted` (Footprint, Zero-Bloat & Privacy Angle)
- **Title:** `Statera v0.16.0: Single ~40 MB static Rust binary (FROM scratch, 0 CVEs) for accounting, CRM, docs & ops — MIT/Apache-2.0`
- **Core Talking Points:**
  - Single container, zero Redis/RabbitMQ/Python runtime stack, ~40 MB binary, runs happily on a modest ARM64 or x86_64 VPS (`linux/amd64` + `linux/arm64`).
  - Passkey WebAuthn + TOTP step-up, copy-paste Caddy/Nginx/Traefik/Tailscale Serve guide (`docs/SELF-HOSTING.md`), encrypted `age` backups with `--verify-restore`.
  - 30 toggleable modules (enable only `minimal-books` if you just want accounting + document vault).
  - Full honesty table distinguishing native features vs optional local bridges vs planned hardware bridges.

### C. `r/rust` (Engineering Deep-Dive Angle)
- **Title:** `Shipping a 150k-LOC #![forbid(unsafe_code)] single-binary ERP/accounting OS in Rust with 527 machine-checked proofs and <=500 LOC file caps`
- **Core Talking Points:**
  - Single-source `specifications/*.toml` compiled deterministically into both formal proof modules and `crates/statera-core/src/verified_kernels/` with zero-drift CI enforcement.
  - Pedantic Clippy (`-D warnings`), `unwrap_used = "warn"`, `<= 500` LOC CI check across every `.rs`/`.ts`/`.tsx`/`.css` file.
  - Pure-Rust stack: Axum, rusqlite WAL, Tantivy search, `lettre` MIME + OAuth2, `rust_xlsxwriter` + `calamine` `.xlsx`, `wasmi` fuel-metered zero-import extension sandbox, static musl `FROM scratch` build (~37–40 MB stripped with `opt-level = "s"` + thin LTO).

### D. YouTube / Self-Hosted Creator 1-Email Gift Pitch
- **Subject:** `Quick gift for a future episode: 40 MB zero-CVE Rust self-hosted ops & accounting binary`
- **Body (Keep under 120 words):**
  > Hi [Name],
  >
  > Big fan of your self-hosting deep dives — especially how ruthlessly you check RAM footprint and Docker security.
  >
  > I just shipped **Statera v0.16.0** (`MIT OR Apache-2.0`): a single ~40 MB static Rust binary (`FROM scratch`, UID 1000, 0 CVEs) combining double-entry accounting, GoBD/DATEV exports, Calm Mail, CRM, and 30 toggleable modules.
  >
  > Zero ask to cover it — if you ever want a 60-second test drive, `statera demo --port 8080` spins up a seeded local sandbox in 3 seconds, and `docs/SELF-HOSTING.md` has ready-to-paste Docker Compose + Caddy/Tailscale configs.
  >
  > Repo: https://github.com/HemangKumawat/statera
  >
  > Cheers,
  > Hemang

### E. Product Hunt Timing
- **Recommended Timing:** Launch on Product Hunt **only after** Show HN + `r/selfhosted` + `r/rust` feedback has been absorbed into a `v0.16.1` polish release (typically 1–2 weeks later, Tuesday–Thursday 00:01 PT).
- **Assets to prepare beforehand:** 60-second silent screen recording (Setup Wizard -> E-Rechnung drop -> DATEV export -> Chalk/Obsidian toggle -> `⌘J` Studio), crisp screenshots at 1440×900, and live GitHub Pages landing site (`website/`).

---

## 2. Day-1 Directory & App-Store Submission Checklist

Verify that the `v0.16.0` tag, multi-arch GHCR image, and GitHub Pages site are live first, then submit manually (human-authored descriptions):

| Directory / Ecosystem | Target | Submission Prep | Status |
|---|---|---|---|
| **dashboard-icons** | `walkxcode/dashboard-icons` | Submit crisp `assets/icon.svg` + `assets/icon.png` for Homepage/Dashy/self-hoster dashboards | [ ] |
| **selfh.st** | `selfh.st/apps` + weekly newsletter tip | Submit app listing + SVG icon + honest feature summary | [ ] |
| **OpenAlternative** | `openalternative.co` | Submit under Self-Hosted Accounting / Operations (`MIT OR Apache-2.0`) | [ ] |
| **European Alternatives** | `european-alternatives.eu` | Highlight German/EU self-hosting, no-AVV advantage, `DATEV` / `XRechnung` / `SKR42` | [ ] |
| **openCode.de** | `opencode.de` (German Public Sector / ZenDiS) | Verify `publiccode.yml` schema validity and submit for German public-sector & university visibility | [ ] |
| **Dokploy** | `Dokploy/templates` | Submit pinned `ghcr.io/hemangkumawat/statera:0.16.0` Compose template | [ ] |
| **Umbrel** | Community App Store repo | Submit `umbrel-app.yml` + `docker-compose.yml` (`UID 1000:1000`, `STATERA_PUBLIC_URL` note) | [ ] |
| **CasaOS** | `IceWhaleTech/CasaOS-AppStore` | Submit Compose app manifest with `assets/icon.png` | [ ] |
| **Runtipi** | `runtipi/runtipi-appstore` | Submit `config.json` + `docker-compose.json` | [ ] |
| **Proxmox DevScripts** | `community-scripts/ProxmoxVE` | Submit clean LXC installer script downloading signed release binary | [ ] |

---

## 3. Milestone-Gated Directories (DO NOT Submit Early!)

| Directory | Hard Gate / Policy | Earliest Action |
|---|---|---|
| **`awesome-selfhosted`** | **HARD 4-MONTH AGE GATE + STRICT ZERO-LLM POLICY:** Repository created `2026-12-08` → earliest eligible submission date is **`2027-04-08`**. Furthermore, `awesome-selfhosted` enforces a strict **ban on AI-written YAML entries and AI-authored PRs**. | **Calendar reminder: `2027-04-08` (HUMAN-ONLY).** Do **not** pre-generate YAML or PR text with an LLM. On or after `2027-04-08`, the human maintainer must read `awesome-selfhosted`'s live `CONTRIBUTING.md` and author the submission personally from scratch. |
| **Coolify One-Click Services** | Community traction & maintenance signal (~1,000+ GitHub stars or strong user demand in Coolify Discussions). | Open Coolify service template PR once community traction reaches milestone (~1k★) and Docker Compose template has live user reports. |
