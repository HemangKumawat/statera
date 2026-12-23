#!/usr/bin/env bash
# Statera — Transparent 1-Command Installer for Omarchy / Arch / Ubuntu Linux
# Builds the embedded UI + single Rust binary (if not prebuilt), initializes a
# local data directory under ~/.local/share/statera, installs a systemd --user
# service listening on 127.0.0.1:8432, and runs `statera doctor` to prove health.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/statera"
DB_PATH="${DATA_DIR}/statera.db"
if [ ! -f "${DB_PATH}" ] && [ -f "${DATA_DIR}/statera.sqlite" ]; then
  DB_PATH="${DATA_DIR}/statera.sqlite"
fi
PORT="${STATERA_PORT:-8432}"
if ! printf '%s' "${PORT}" | grep -Eq '^[0-9]+$' || [ "$((10#${PORT}))" -lt 1 ] || [ "$((10#${PORT}))" -gt 65535 ]; then
  echo "ERROR: Invalid STATERA_PORT '${PORT}' (must be 1..65535)" >&2
  exit 1
fi
PORT="$((10#${PORT}))"
DEMO_MODE="${STATERA_DEMO:-0}"
ENV_FILE="${DATA_DIR}/statera.env"
UNIT_DIR="${HOME}/.config/systemd/user"
ENV_FISCAL_MODE=""
UNIT_FISCAL_MODE=""
if [ -f "${ENV_FILE}" ]; then
  ENV_FISCAL_MODE="$(sed -n 's/^STATERA_FISCAL_MODE=//p' "${ENV_FILE}" | tail -n1 | tr -d "\"' \t\r\n")"
fi
if [ -f "${UNIT_DIR}/statera.service" ]; then
  UNIT_FISCAL_MODE="$(sed -n 's/.*--fiscal-mode[= ]*"\{0,1\}\([a-z0-9_]*\).*/\1/p' "${UNIT_DIR}/statera.service" | tail -n1 | tr -d '\r\n')"
fi
if [ "${ENV_FISCAL_MODE}" = "de_prod" ] || [ "${UNIT_FISCAL_MODE}" = "de_prod" ]; then
  EXISTING_FISCAL_MODE="de_prod"
elif [ -n "${ENV_FISCAL_MODE}" ]; then
  EXISTING_FISCAL_MODE="${ENV_FISCAL_MODE}"
else
  EXISTING_FISCAL_MODE="${UNIT_FISCAL_MODE}"
fi
DEFAULT_FISCAL_MODE="de_prod"
if [ "${DEMO_MODE}" = "1" ]; then
  DEFAULT_FISCAL_MODE="dev_sandbox"
fi
if [ -n "${STATERA_FISCAL_MODE:-}" ]; then
  FISCAL_MODE="${STATERA_FISCAL_MODE}"
elif [ -n "${EXISTING_FISCAL_MODE}" ]; then
  FISCAL_MODE="${EXISTING_FISCAL_MODE}"
else
  FISCAL_MODE="${DEFAULT_FISCAL_MODE}"
fi
case "${FISCAL_MODE}" in
  de_prod|dev_sandbox) ;;
  *) echo "ERROR: Invalid STATERA_FISCAL_MODE '${FISCAL_MODE}' (must be de_prod or dev_sandbox)" >&2; exit 1 ;;
esac
if [ -f "${DB_PATH}" ] && [ "${EXISTING_FISCAL_MODE}" = "de_prod" ] && [ "${FISCAL_MODE}" != "de_prod" ]; then
  echo "ERROR: Refusing to downgrade an existing de_prod installation to '${FISCAL_MODE}' on upgrade." >&2
  exit 1
fi

mkdir -p "${BIN_DIR}" "${DATA_DIR}"
chmod 0700 "${DATA_DIR}"

INIT_IN_PROGRESS=0
UPGRADE_BACKUP=""
MANIFEST_TMP=""
INSTALL_SUCCESS=0
cleanup_on_exit() {
  rm -f "${BIN_DIR}/statera.tmp"
  if [ -n "${MANIFEST_TMP}" ]; then
    rm -f "${MANIFEST_TMP}"
  fi
  if [ "${INSTALL_SUCCESS}" != "1" ]; then
    if [ "${INIT_IN_PROGRESS}" = "1" ]; then
      rm -f "${DB_PATH}" "${DB_PATH}-wal" "${DB_PATH}-shm" \
            "${DATA_DIR}/.statera.mldsa65.key" "${DATA_DIR}/.statera.merkle-anchors.jsonl"
    fi
    if [ -n "${UPGRADE_BACKUP}" ] && [ -x "${UPGRADE_BACKUP}" ]; then
      echo "==> Upgrade failed; rolling back to previous verified binary ${UPGRADE_BACKUP}..." >&2
      mv -f "${UPGRADE_BACKUP}" "${BIN_DIR}/statera"
      if command -v systemctl >/dev/null 2>&1; then
        systemctl --user daemon-reload >/dev/null 2>&1 || true
        systemctl --user start statera.service >/dev/null 2>&1 || true
      fi
    fi
  elif [ -n "${UPGRADE_BACKUP}" ]; then
    rm -f "${UPGRADE_BACKUP}"
  fi
}
trap cleanup_on_exit EXIT

if command -v systemctl >/dev/null 2>&1 && systemctl --user is-active --quiet statera.service 2>/dev/null; then
  echo "==> Stopping running statera.service before upgrade/check..."
  systemctl --user stop statera.service
fi

if [ ! -x "${BIN_DIR}/statera" ] || [ "${STATERA_REBUILD:-0}" = "1" ]; then
  if [ -x "${BIN_DIR}/statera" ]; then
    UPGRADE_BACKUP="${BIN_DIR}/statera.prev.$$"
    cp -p "${BIN_DIR}/statera" "${UPGRADE_BACKUP}"
  fi
  if [ "${STATERA_FROM_SOURCE:-0}" != "1" ] && [ -x "${REPO_ROOT}/dist/statera" ]; then
    echo "==> Installing prebuilt static Statera binary from dist/statera..."
    install -m 0755 "${REPO_ROOT}/dist/statera" "${BIN_DIR}/statera.tmp"
    mv -f "${BIN_DIR}/statera.tmp" "${BIN_DIR}/statera"
  elif [ "${STATERA_FROM_SOURCE:-0}" != "1" ] && command -v curl >/dev/null 2>&1 && [ -n "${STATERA_RELEASE_URL:-}" ]; then
    echo "==> Downloading prebuilt static Statera release binary (HTTPS TLS >= 1.2)..."
    curl --proto '=https' --tlsv1.2 -fsSL "${STATERA_RELEASE_URL}" -o "${BIN_DIR}/statera.tmp"
    if [ -n "${STATERA_RELEASE_SHA256:-}" ]; then
      echo "${STATERA_RELEASE_SHA256}  ${BIN_DIR}/statera.tmp" | sha256sum -c -
    elif [ -n "${STATERA_RELEASE_MANIFEST_URL:-}" ] && [ -x "${BIN_DIR}/statera" ]; then
      MANIFEST_TMP="$(mktemp "${DATA_DIR}/ota-manifest.XXXXXX.json")"
      curl --proto '=https' --tlsv1.2 -fsSL "${STATERA_RELEASE_MANIFEST_URL}" -o "${MANIFEST_TMP}"
      MIN_SEQ="${STATERA_MIN_SEQ:-}"
      if [ -z "${MIN_SEQ}" ]; then
        CUR_VER="$("${BIN_DIR}/statera" --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
        if [ -z "${CUR_VER}" ]; then
          echo "ERROR: Cannot determine current Statera version for anti-rollback floor; aborting upgrade." >&2
          exit 1
        fi
        IFS=. read -r MAJ MIN PAT <<< "${CUR_VER}"
        MIN_SEQ="$(( 10#${MAJ} * 1000000 + 10#${MIN} * 10000 + 10#${PAT} * 100 ))"
      elif ! printf '%s' "${MIN_SEQ}" | grep -Eq '^[0-9]+$'; then
        echo "ERROR: Invalid STATERA_MIN_SEQ '${MIN_SEQ}'" >&2
        exit 1
      fi
      "${BIN_DIR}/statera" ota verify-manifest --manifest "${MANIFEST_TMP}" --binary "${BIN_DIR}/statera.tmp" --min-seq "${MIN_SEQ}" >/dev/null
    else
      echo "ERROR: Fresh STATERA_RELEASE_URL installs require STATERA_RELEASE_SHA256 (ota verify-manifest requires an already-installed trusted ${BIN_DIR}/statera)" >&2
      exit 1
    fi
    chmod 0755 "${BIN_DIR}/statera.tmp"
    mv -f "${BIN_DIR}/statera.tmp" "${BIN_DIR}/statera"
  else
    echo "==> Building embedded React UI (source build)..."
    (cd "${REPO_ROOT}/ui/app" && npm ci --no-audit --no-fund && npm run build)
    echo "==> Building single stripped Statera Rust binary (source build)..."
    (cd "${REPO_ROOT}" && cargo build --release --locked -p statera-cli --bin statera --features wasm,postgres)
    install -m 0755 "${REPO_ROOT}/target/release/statera" "${BIN_DIR}/statera.tmp"
    if command -v strip >/dev/null 2>&1; then
      strip "${BIN_DIR}/statera.tmp"
    fi
    mv -f "${BIN_DIR}/statera.tmp" "${BIN_DIR}/statera"
  fi
fi

if [ ! -f "${DB_PATH}" ]; then
  PROFILE="${STATERA_PROFILE:-minimal-books}"
  if [ "${PROFILE}" = "hospitality" ]; then
    PROFILE="hospitality-starter"
  fi
  echo "==> Initializing Statera workspace (profile=${PROFILE}) at ${DB_PATH}..."
  INIT_IN_PROGRESS=1
  if [ "${DEMO_MODE}" = "1" ]; then
    "${BIN_DIR}/statera" --db "${DB_PATH}" seed-demo
    "${BIN_DIR}/statera" --db "${DB_PATH}" module profile "${PROFILE}"
    echo "==> Demo Preview Mode active (dev_sandbox). Switch to de_prod for production passkey-only operation."
  else
    case "${PROFILE}" in
      *ngo*|*verein*|*community*|*nonprofit*) CHART_PRESET="de_skr42" ;;
      *university*|*lab*|*science*) CHART_PRESET="de_uni_drittmittel" ;;
      *manufacturing*|*property*|*estate*|*skr04*) CHART_PRESET="de_skr04" ;;
      *) CHART_PRESET="de_skr03" ;;
    esac
    "${BIN_DIR}/statera" --db "${DB_PATH}" init --name "${STATERA_COMPANY:-My Company GmbH}" --country "${STATERA_COUNTRY:-DE}" --preset "${STATERA_PRESET:-${CHART_PRESET}}"
    "${BIN_DIR}/statera" --db "${DB_PATH}" module profile "${PROFILE}"
    echo "==> Production Passkey-Only Mode: enroll your first Owner Passkey via http://localhost:${PORT}/enroll/<token> below:"
    "${BIN_DIR}/statera" --db "${DB_PATH}" auth invite --email "${STATERA_OWNER_EMAIL:-owner@statera.local}" --name "Owner" --role owner
  fi
  INIT_IN_PROGRESS=0
fi

echo "==> Running statera doctor..."
"${BIN_DIR}/statera" --db "${DB_PATH}" doctor

if [ ! -f "${ENV_FILE}" ]; then
  WEBHOOK_SECRET="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
  (umask 0077 && printf 'STATERA_WEBHOOK_SECRET=%s\nSTATERA_FISCAL_MODE=%s\n' "${WEBHOOK_SECRET}" "${FISCAL_MODE}" > "${ENV_FILE}")
else
  (
    umask 0077
    ENV_TMP="${ENV_FILE}.tmp.$$"
    grep -v '^STATERA_FISCAL_MODE=' "${ENV_FILE}" > "${ENV_TMP}" || true
    printf 'STATERA_FISCAL_MODE=%s\n' "${FISCAL_MODE}" >> "${ENV_TMP}"
    chmod 0600 "${ENV_TMP}"
    mv -f "${ENV_TMP}" "${ENV_FILE}"
  )
fi
chmod 0600 "${ENV_FILE}"

mkdir -p "${UNIT_DIR}"
cat > "${UNIT_DIR}/statera.service" <<EOF
[Unit]
Description=Statera ERP & Growth CRM (Single-Binary Rust)
After=network-online.target

[Service]
Type=simple
UMask=0077
EnvironmentFile="${ENV_FILE}"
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
  READY=0
  for _ in $(seq 1 20); do
    if "${BIN_DIR}/statera" container healthcheck --port "${PORT}" >/dev/null 2>&1; then
      READY=1
      break
    fi
    sleep 1
  done
  if [ "${READY}" != "1" ]; then
    echo "ERROR: Statera did not pass /up healthcheck on port ${PORT} within 20s" >&2
    exit 1
  fi
fi

INSTALL_SUCCESS=1
echo ""
echo "✓ Statera is ready at http://localhost:${PORT}"
echo "  (Use localhost rather than 127.0.0.1 so browser Passkey/WebAuthn works natively.)"
echo "  Open Settings → Setup & Backups to finish company profile, mailbox & backups."
