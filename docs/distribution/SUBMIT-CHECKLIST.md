# Statera Distribution & Directory Submission Runbook (`v0.16.0`)

Actionable Day-1 through Wave-3 execution checklist referencing every distribution manifest already shipped in this repository. Keep descriptions factual, understated, and verifiable against live release artifacts.

> **Marketing & German § 5 UWG Honesty Rule:** Describe German accounting and tax features strictly as factual software capabilities (double-entry ledger, append-only audit trail, `DATEV EXTF v700` export, `XRechnung`/`ZUGFeRD`, `GoBD Z3` export, `ELSTER` sidecar, `BSI TSE` receipt signing). Never claim third-party certification, official seals, or blanket statutory guarantees.

---

## 0. Pre-Flight Release & Manifest Verification Gate

Confirm the `v0.16.0` tag, multi-arch GHCR container (`linux/amd64` + `linux/arm64`, Trivy 0 CVE), and GitHub Release assets (`SHA256SUMS`, `statera-v0.16.0-linux-amd64.tar.gz`, `statera-v0.16.0-linux-arm64.tar.gz`, `.deb`, `.rpm`, `.pkg.tar.zst`, `.apk`, CycloneDX SBOM) are published via `.github/workflows/release-container.yml`, then run every local check before opening any external PR or form submission:

```bash
# 1. Verify version & repository URL parity across all deploy/packaging/publiccode manifests
node scripts/check_version_sync.mjs

# 2. Verify zero policy/terminology/accessibility regressions across repo & docs
node ui/app/scripts/ui_honesty_check.mjs

# 3. Validate every Compose manifest syntax locally
for f in \
  docker-compose.yml \
  deploy/dokploy/statera/docker-compose.yml \
  deploy/casaos/Apps/Statera/docker-compose.yml \
  deploy/runtipi/apps/statera/docker-compose.yml \
  deploy/coolify/docker-compose.yaml \
  deploy/umbrel/statera-erp/docker-compose.yml; do
  docker compose -f "$f" config --quiet
done

# 4. Validate Proxmox LXC installer scripts & JSON manifests
bash -n deploy/proxmox/ct/statera.sh deploy/proxmox/install/statera-install.sh
python3 -m json.tool deploy/dokploy/statera/meta.json > /dev/null
python3 -m json.tool deploy/runtipi/apps/statera/config.json > /dev/null

# 5. Validate publiccode.yml against the official publiccode.yml 0.4 schema (requires publiccode-parser)
# https://github.com/italia/publiccode-parser-go
publiccode-parser publiccode.yml
```

---

## 1. Wave 0 (Day-1 Morning) — Icon Registries & Native Package Managers

Submit icons and packages first so downstream app stores and directories can resolve Statera's official vector/PNG artwork and release binaries cleanly.

| Target | Portal / Repo URL | Repo Manifest(s) | Validation & Submission Steps | Status |
|---|---|---|---|---|
| **Dashboard Icons** | `https://github.com/homarr-labs/dashboard-icons` | `assets/icon.svg`, `assets/icon.png` | Fork repo, add `svg/statera.svg` + `png/statera.png` (and `webp` if required by repo script), update `meta/metadata.json` per repo `CONTRIBUTING.md`, open PR. | [ ] |
| **selfh.st Icons** | `https://github.com/selfhst/icons` | `assets/icon.svg`, `assets/icon.png` | Fork repo, add `svg/statera.svg` + `png/statera.png`, update `index.json` per repo template, open PR (used directly by `selfh.st/apps`). | [ ] |
| **Homebrew Tap** | `https://github.com/HemangKumawat/homebrew-tap` | `packaging/homebrew/statera.rb.tmpl` | Substitute `{{VERSION}}`, `{{SHA256_LINUX_AMD64}}`, and `{{SHA256_LINUX_ARM64}}` from GitHub Release `SHA256SUMS` into `Formula/statera.rb`; validate with `brew audit --strict --online Formula/statera.rb` and `brew install --build-from-source` / `brew test statera`. | [ ] |
| **AUR (`statera-bin`)** | `https://aur.archlinux.org/packages/statera-bin` (`ssh://aur@aur.archlinux.org/statera-bin.git`) | `packaging/aur/PKGBUILD` | Replace both `'SKIP'` checksums in `PKGBUILD` with exact `SHA256SUMS` digests from `v0.16.0` release; run `makepkg --printsrcinfo > .SRCINFO`, `namcap PKGBUILD`, test install in clean Arch container, then push to AUR Git remote. | [ ] |
| **Linux Packages (`.deb`/`.rpm`/`.pkg.tar.zst`/`.apk`)** | `https://github.com/HemangKumawat/statera/releases/tag/v0.16.0` | `packaging/nfpm.yaml`, `packaging/scripts/postinstall.sh`, `packaging/systemd/statera.{service,sysusers,tmpfiles}` | Verify CI uploaded all 4 nFPM formats + `SHA256SUMS` on GitHub Release; smoke-test `dpkg -I`, `rpm -qpi`, and `systemd-analyze verify packaging/systemd/statera.service`. | [ ] |

---

## 2. Wave 1 (Day-1 to Day-3) — Self-Hosted Directories & European / Public-Sector Portals

Submit manually with concise, honest technical descriptions (single ~40 MB static Rust binary, `FROM scratch` multi-arch container, `MIT OR Apache-2.0`, 30 toggleable modules, local-first accounting/CRM/documents).

| Directory / Portal | Submission URL | Repo Source of Truth | Key Submission Notes | Status |
|---|---|---|---|---|
| **selfh.st** | `https://selfh.st/submit/` | `README.md`, `assets/icon.svg` | Submit after `selfhst/icons` PR is open/merged; include GitHub URL, `MIT OR Apache-2.0`, self-hosted tags (`ERP`, `Accounting`, `CRM`, `Documents`). | [ ] |
| **OpenAlternative** | `https://openalternative.co/submit` | `README.md`, `publiccode.yml` | Submit GitHub URL (`https://github.com/HemangKumawat/statera`), choose Self-Hosted Accounting / Operations / CRM categories. | [ ] |
| **European Alternatives** | `https://european-alternatives.eu` | `README_de_DE.md`, `publiccode.yml`, `docs/compliance-de/` | Highlight EU/German self-hosting, local SQLite/PostgreSQL storage, zero cloud telemetry, `SKR03`/`SKR04`/`SKR42`, `DATEV EXTF`, `XRechnung`/`ZUGFeRD`. | [ ] |
| **AlternativeTo** | `https://alternativeto.net` | `README.md`, `website/` | Create product entry with `Open Source` (`MIT OR Apache-2.0`), `Self-Hosted`, `Linux`, `Web`, and factual feature summary. | [ ] |
| **openCode.de (ZenDiS)** | `https://gitlab.opencode.de` | `publiccode.yml` | Mirror or register repository on `gitlab.opencode.de` with validated `publiccode.yml` (`publiccodeYmlVersion: "0.4"`, `de`/`at`/`ch` public-sector, university, and nonprofit scopes). | [ ] |

---

## 3. Wave 2 (Week 1 to Week 2) — Self-Hosted App Stores & Infrastructure Templates

Every manifest below is already pinned to `ghcr.io/hemangkumawat/statera:0.16.0` (rootless `1000:1000`, read-only rootfs, `cap_drop: ALL`, `no-new-privileges:true`). Re-verify container pull on both `amd64` and `arm64` before opening PRs.

| Ecosystem | Upstream Target Repo | Repo Manifest(s) | Pre-PR Validation & Checklist | Status |
|---|---|---|---|---|
| **Dokploy** | `https://github.com/Dokploy/templates` | `deploy/dokploy/statera/docker-compose.yml`, `deploy/dokploy/statera/meta.json`, `deploy/dokploy/statera/template.toml`, `deploy/dokploy/statera/logo.svg` | Copy `deploy/dokploy/statera/` into `blueprints/statera/`, run Dokploy's blueprint validation script (`pnpm run validate` or repo CI command), verify domain/password variables (`${domain}`, `${password:64}`), open PR. | [ ] |
| **CasaOS Official** | `https://github.com/IceWhaleTech/CasaOS-AppStore` | `deploy/casaos/Apps/Statera/docker-compose.yml` | Copy into `Apps/Statera/docker-compose.yml`, verify `x-casaos` icon/thumbnail URLs resolve `200 OK`, validate Compose schema & `store_app_id`, open PR. | [ ] |
| **CasaOS Play (Community)** | `https://github.com/Cp0204/CasaOS-AppStore-Play` | `deploy/casaos/Apps/Statera/docker-compose.yml` | Submit the same validated CasaOS Compose manifest to `Cp0204/CasaOS-AppStore-Play` for faster community availability while official review runs. | [ ] |
| **Umbrel** | `https://github.com/getumbrel/umbrel-apps` (or standalone Community App Store repo) | `deploy/umbrel/umbrel-app-store.yml`, `deploy/umbrel/statera-erp/umbrel-app.yml`, `deploy/umbrel/statera-erp/docker-compose.yml` | Publish `deploy/umbrel/` as an immediately installable Community App Store URL first, test fresh install on Umbrel OS (`port: 8432`, `app_proxy` -> `8080`), then submit PR to `getumbrel/umbrel-apps` once screenshots (`gallery:`) are captured. | [ ] |
| **Runtipi** | `https://github.com/runtipi/runtipi-appstore` | `deploy/runtipi/apps/statera/config.json`, `deploy/runtipi/apps/statera/docker-compose.yml` | Add `metadata/logo.jpg` and `metadata/description.md` matching Runtipi's store schema, run Runtipi appstore validator (`bun test` / repo CI), open PR. | [ ] |
| **Proxmox VE Helper-Scripts** | `https://github.com/community-scripts/DevScripts` | `deploy/proxmox/ct/statera.sh`, `deploy/proxmox/install/statera-install.sh` | Run `shellcheck` + `bash -n` on both scripts, test full Debian 13 unprivileged LXC creation + `update_script` path on a live Proxmox VE node, then open PR in `community-scripts/DevScripts` (standard staging repo before promotion to `ProxmoxVE`). | [ ] |

---

## 4. Wave 3 (Milestone-Gated) — Do Not Submit Early

Submitting before a registry's eligibility gate causes automatic rejection or permanent blocks. Hold both items below until their exact prerequisite is met.

| Ecosystem | Target Repo | Repo Manifest(s) | Hard Gate / Policy | Earliest Action | Status |
|---|---|---|---|---|---|
| **Coolify One-Click Services** | `https://github.com/coollabsio/coolify` | `deploy/coolify/docker-compose.yaml` | **Community traction gate (~1,000+ GitHub stars** or active user requests in Coolify Discussions + confirmed live deploys). | Verify `deploy/coolify/docker-compose.yaml` (`SERVICE_URL_STATERA_8080`, `SERVICE_PASSWORD_WEBHOOK`) against latest Coolify template format once Statera reaches ~1k★, then open PR. | [ ] |
| **`awesome-selfhosted`** | `https://github.com/awesome-selfhosted/awesome-selfhosted-data` | *(None — human-authored only)* | **HARD 4-MONTH AGE GATE + STRICT ZERO-LLM / HUMAN-ONLY RULE:** Repository created `2026-12-08` -> earliest eligible submission date is **`2027-04-08`**. `awesome-selfhosted` strictly bans AI-generated YAML entries and AI-authored PRs. | **Calendar reminder: `2027-04-08` (HUMAN-ONLY).** Do **not** generate YAML or PR text with an LLM. On or after `2027-04-08`, the human maintainer must read `awesome-selfhosted`'s live `CONTRIBUTING.md` and write the submission completely by hand. | [ ] |
