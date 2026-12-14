#!/usr/bin/env bash
# Statera — Transparent 1-Command Installer for Omarchy / Arch / Ubuntu Linux
# Builds the embedded UI + single Rust binary (if not prebuilt), initializes a
# local data directory under ~/.local/share/statera, installs a systemd --user
# service listening on 127.0.0.1:8432, and runs `statera doctor` to prove health.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/statera"
DB_PATH="${DATA_DIR}/statera.sqlite"
PORT="${STATERA_PORT:-8432}"
DEMO_MODE="${STATERA_DEMO:-1}"
DEFAULT_FISCAL_MODE="de_prod"
if [ "${DEMO_MODE}" = "1" ]; then
  DEFAULT_FISCAL_MODE="dev_sandbox"
fi
FISCAL_MODE="${STATERA_FISCAL_MODE:-${DEFAULT_FISCAL_MODE}}"

mkdir -p "${BIN_DIR}" "${DATA_DIR}"
chmod 0700 "${DATA_DIR}"

if command -v systemctl >/dev/null 2>&1 && systemctl --user is-active --quiet statera.service 2>/dev/null; then
  echo "==> Stopping running statera.service before upgrade/check..."
  systemctl --user stop statera.service
fi

if [ ! -x "${BIN_DIR}/statera" ] || [ "${STATERA_REBUILD:-0}" = "1" ]; then
  if [ "${STATERA_FROM_SOURCE:-0}" != "1" ] && [ -x "${REPO_ROOT}/dist/statera" ]; then
    echo "==> Installing prebuilt static Statera binary from dist/statera..."
    install -m 0755 "${REPO_ROOT}/dist/statera" "${BIN_DIR}/statera"
  elif [ "${STATERA_FROM_SOURCE:-0}" != "1" ] && command -v curl >/dev/null 2>&1 && [ -n "${STATERA_RELEASE_URL:-}" ]; then
    echo "==> Downloading prebuilt static Statera release binary..."
    curl -fsSL "${STATERA_RELEASE_URL}" -o "${BIN_DIR}/statera.tmp"
    if [ -n "${STATERA_RELEASE_SHA256:-}" ]; then
      echo "${STATERA_RELEASE_SHA256}  ${BIN_DIR}/statera.tmp" | sha256sum -c -
    elif [ -n "${STATERA_RELEASE_MANIFEST_URL:-}" ] && [ -x "${BIN_DIR}/statera" ]; then
      # Upgrade path: verify the newly downloaded binary using the ALREADY-installed trusted binary (never self-execute unverified downloads).
      curl -fsSL "${STATERA_RELEASE_MANIFEST_URL}" -o "${DATA_DIR}/ota-manifest.json"
      "${BIN_DIR}/statera" ota verify-manifest --manifest "${DATA_DIR}/ota-manifest.json" --binary "${BIN_DIR}/statera.tmp" --min-seq 0 >/dev/null
    else
      echo "ERROR: Fresh STATERA_RELEASE_URL installs require STATERA_RELEASE_SHA256 (ota verify-manifest requires an already-installed trusted ${BIN_DIR}/statera)" >&2
      rm -f "${BIN_DIR}/statera.tmp"
      exit 1
    fi
    install -m 0755 "${BIN_DIR}/statera.tmp" "${BIN_DIR}/statera"
    rm -f "${BIN_DIR}/statera.tmp"
  else
    echo "==> Building embedded React UI (source build)..."
    (cd "${REPO_ROOT}/ui/app" && npm ci --no-audit --no-fund && npm run build)
    echo "==> Building single stripped Statera Rust binary (source build)..."
    (cd "${REPO_ROOT}" && cargo build --release --locked -p statera-cli --bin statera --features wasm,postgres)
    install -m 0755 "${REPO_ROOT}/target/release/statera" "${BIN_DIR}/statera"
    strip "${BIN_DIR}/statera" 2>/dev/null || true
  fi
fi

if [ ! -f "${DB_PATH}" ]; then
  echo "==> Initializing Statera hospitality-de workspace at ${DB_PATH}..."
  if [ "${STATERA_DEMO:-1}" = "1" ]; then
    "${BIN_DIR}/statera" --db "${DB_PATH}" seed-demo
    echo "==> Open-Kitchen Mode active (zero passkey wall). Auto-seals to Passkey-Only on first Master/Chef passkey enrollment."
  else
    "${BIN_DIR}/statera" --db "${DB_PATH}" init --name "${STATERA_COMPANY:-My Restaurant GmbH}" --country DE --preset hospitality
    echo "==> Open-Kitchen Mode active until Master/Chef registers this one-time passkey invite (auto-seals on completion):"
    "${BIN_DIR}/statera" --db "${DB_PATH}" auth invite --email "${STATERA_OWNER_EMAIL:-owner@statera.local}" --name "Master Chef" --role owner
  fi
fi

echo "==> Running statera doctor..."
"${BIN_DIR}/statera" --db "${DB_PATH}" doctor

ENV_FILE="${DATA_DIR}/statera.env"
if [ ! -f "${ENV_FILE}" ]; then
  WEBHOOK_SECRET="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
  umask 0077
  printf 'STATERA_WEBHOOK_SECRET=%s\n' "${WEBHOOK_SECRET}" > "${ENV_FILE}"
  chmod 0600 "${ENV_FILE}"
fi

UNIT_DIR="${HOME}/.config/systemd/user"
mkdir -p "${UNIT_DIR}"
cat > "${UNIT_DIR}/statera.service" <<EOF
[Unit]
Description=Statera ERP & Growth CRM (Single-Binary Rust)
After=network-online.target

[Service]
Type=simple
UMask=0077
EnvironmentFile=${ENV_FILE}
ExecStart="${BIN_DIR}/statera" --db "${DB_PATH}" serve --host 127.0.0.1 --port "${PORT}" --fiscal-mode "${FISCAL_MODE}"
Restart=on-failure
RestartSec=3

[Install]
WantedBy=default.target
EOF

if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload
  systemctl --user enable statera.service
  systemctl --user restart statera.service
  if command -v curl >/dev/null 2>&1; then
    curl -fsS --retry 15 --retry-delay 1 "http://127.0.0.1:${PORT}/up" >/dev/null
  fi
fi

echo ""
echo "✓ Statera is ready at http://127.0.0.1:${PORT}"
echo "  Open Trust → Setup Wizard & Backups to finish company profile, IBAN bank driver & BYO-AI."
