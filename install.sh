#!/bin/sh
# Statera — Standalone Zero-Clone Installer for Linux (amd64 & arm64)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/HemangKumawat/statera/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/HemangKumawat/statera/main/install.sh | sh -s -- --version 0.17.0
#   curl -fsSL https://raw.githubusercontent.com/HemangKumawat/statera/main/install.sh | sudo sh -s -- --system
set -eu

main() {
  MODE="user"
  REQ_VERSION=""
  REPO="${STATERA_REPO:-HemangKumawat/statera}"
  PORT="${STATERA_PORT:-8432}"
  PROFILE="${STATERA_PROFILE:-minimal-books}"
  COMPANY="${STATERA_COMPANY:-My Company GmbH}"
  COUNTRY="${STATERA_COUNTRY:-DE}"
  OWNER_EMAIL="${STATERA_OWNER_EMAIL:-owner@statera.local}"
  DEMO_MODE="${STATERA_DEMO:-0}"

  while [ "$#" -gt 0 ]; do
    case "$1" in
      --user)
        MODE="user"
        shift
        ;;
      --system)
        MODE="system"
        shift
        ;;
      --version)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --version requires a value (e.g. 0.17.0)" >&2
          exit 1
        fi
        REQ_VERSION="$2"
        shift 2
        ;;
      --version=*)
        REQ_VERSION="${1#--version=}"
        shift
        ;;
      --port)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --port requires a value (1..65535)" >&2
          exit 1
        fi
        PORT="$2"
        shift 2
        ;;
      --port=*)
        PORT="${1#--port=}"
        shift
        ;;
      --profile)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --profile requires a value" >&2
          exit 1
        fi
        PROFILE="$2"
        shift 2
        ;;
      --company)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --company requires a value" >&2
          exit 1
        fi
        COMPANY="$2"
        shift 2
        ;;
      --country)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --country requires a value" >&2
          exit 1
        fi
        COUNTRY="$2"
        shift 2
        ;;
      --email)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --email requires a value" >&2
          exit 1
        fi
        OWNER_EMAIL="$2"
        shift 2
        ;;
      --repo)
        if [ "$#" -lt 2 ]; then
          echo "ERROR: --repo requires an owner/repo slug" >&2
          exit 1
        fi
        REPO="$2"
        shift 2
        ;;
      --demo)
        DEMO_MODE="1"
        shift
        ;;
      -h|--help)
        cat <<'USAGE'
Statera Linux Installer

Options:
  --user              Install for the current user in ~/.local/bin (default)
  --system            Install system-wide in /usr/local/bin with statera service user (requires root)
  --version <ver>     Install a specific release version (default: latest GitHub release)
  --port <port>       HTTP listen port on 127.0.0.1 (default: 8432)
  --profile <slug>    Initial module profile (default: minimal-books)
  --company <name>    Initial organization name (default: My Company GmbH)
  --country <code>    ISO-3166 country code (default: DE)
  --email <email>     Initial owner passkey email (default: owner@statera.local)
  --demo              Seed demo workspace (dev_sandbox)
  --repo <owner/repo> Release repository slug (default: HemangKumawat/statera)
  -h, --help          Show this help text
USAGE
        exit 0
        ;;
      *)
        echo "ERROR: Unknown argument '$1' (run with --help)" >&2
        exit 1
        ;;
    esac
  done

  OS="$(uname -s)"
  if [ "${OS}" != "Linux" ]; then
    echo "ERROR: Standalone install.sh supports Linux (detected '${OS}')." >&2
    if [ "${OS}" = "Darwin" ]; then
      echo "       On macOS, run Statera via Docker Compose (docker compose up -d)." >&2
    fi
    exit 1
  fi

  case "$(uname -m)" in
    x86_64|amd64) ARCH="amd64" ;;
    aarch64|arm64) ARCH="arm64" ;;
    *)
      echo "ERROR: Unsupported CPU architecture '$(uname -m)' (expected x86_64 or aarch64)." >&2
      exit 1
      ;;
  esac

  if ! printf '%s' "${PORT}" | grep -Eq '^[0-9]+$'; then
    echo "ERROR: Invalid port '${PORT}' (must be 1..65535)" >&2
    exit 1
  fi
  PORT="$(printf '%s' "${PORT}" | sed 's/^0*//')"
  if [ -z "${PORT}" ] || [ "${PORT}" -lt 1 ] || [ "${PORT}" -gt 65535 ]; then
    echo "ERROR: Invalid port '${PORT}' (must be 1..65535)" >&2
    exit 1
  fi

  if [ "${MODE}" = "system" ]; then
    if [ "$(id -u)" -ne 0 ]; then
      echo "ERROR: --system install requires root privileges (re-run with sudo)." >&2
      exit 1
    fi
    BIN_DIR="/usr/local/bin"
    DATA_DIR="/var/lib/statera"
    ENV_DIR="/etc/statera"
    ENV_FILE="${ENV_DIR}/statera.env"
    UNIT_FILE="/etc/systemd/system/statera.service"
  else
    BIN_DIR="${HOME}/.local/bin"
    DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/statera"
    ENV_DIR="${DATA_DIR}"
    ENV_FILE="${DATA_DIR}/statera.env"
    UNIT_FILE="${HOME}/.config/systemd/user/statera.service"
  fi
  DB_PATH="${DATA_DIR}/statera.db"
  if [ ! -f "${DB_PATH}" ] && [ -f "${DATA_DIR}/statera.sqlite" ]; then
    DB_PATH="${DATA_DIR}/statera.sqlite"
  fi

  if [ "${DEMO_MODE}" = "1" ]; then
    FISCAL_MODE="${STATERA_FISCAL_MODE:-dev_sandbox}"
  else
    FISCAL_MODE="${STATERA_FISCAL_MODE:-de_prod}"
  fi
  case "${FISCAL_MODE}" in
    de_prod|dev_sandbox) ;;
    *)
      echo "ERROR: Invalid STATERA_FISCAL_MODE '${FISCAL_MODE}' (must be de_prod or dev_sandbox)" >&2
      exit 1
      ;;
  esac

  if [ -n "${REQ_VERSION}" ]; then
    CLEAN_VER="${REQ_VERSION#v}"
    if ! printf '%s' "${CLEAN_VER}" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.]+)?$'; then
      echo "ERROR: Invalid version '${REQ_VERSION}'" >&2
      exit 1
    fi
    RELEASE_BASE="https://github.com/${REPO}/releases/download/v${CLEAN_VER}"
  else
    RELEASE_BASE="https://github.com/${REPO}/releases/latest/download"
  fi
  ASSET_NAME="statera-linux-${ARCH}"

  download_https() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
      curl --proto '=https' --tlsv1.2 -fsSL "${url}" -o "${dest}"
    elif command -v wget >/dev/null 2>&1; then
      wget --https-only --secure-protocol=TLSv1_2 -qO "${dest}" "${url}"
    else
      echo "ERROR: Either curl or wget is required to download Statera." >&2
      exit 1
    fi
  }

  ensure_system_user() {
    if id -u statera >/dev/null 2>&1; then
      return 0
    fi
    if command -v useradd >/dev/null 2>&1; then
      useradd --system --user-group --home-dir /var/lib/statera --no-create-home --shell /usr/sbin/nologin statera
    elif command -v adduser >/dev/null 2>&1; then
      adduser --system --group --home /var/lib/statera --no-create-home --shell /sbin/nologin statera
    else
      echo "ERROR: Cannot create 'statera' system user (neither useradd nor adduser found)." >&2
      exit 1
    fi
  }

  run_as_service_user() {
    if [ "${MODE}" = "system" ]; then
      if command -v runuser >/dev/null 2>&1; then
        runuser -u statera -- "$@"
      elif command -v su >/dev/null 2>&1; then
        su -s /bin/sh statera -c '"$@"' -- sh "$@"
      else
        echo "ERROR: Neither runuser nor su is available to initialize /var/lib/statera as 'statera'." >&2
        exit 1
      fi
    else
      "$@"
    fi
  }

  if [ "${MODE}" = "system" ]; then
    ensure_system_user
  fi

  mkdir -p "${BIN_DIR}" "${DATA_DIR}" "${ENV_DIR}"
  chmod 0700 "${DATA_DIR}"
  if [ "${MODE}" = "system" ]; then
    chown statera:statera "${DATA_DIR}"
    chmod 0750 "${ENV_DIR}"
    chown root:statera "${ENV_DIR}"
  fi

  TMP_BIN="${BIN_DIR}/statera.tmp.$$"
  TMP_META="${DATA_DIR}/statera-verify.$$"
  UPGRADE_BACKUP=""
  INSTALL_SUCCESS="0"

  cleanup() {
    rm -f "${TMP_BIN}" "${TMP_META}"
    if [ "${INSTALL_SUCCESS}" != "1" ] && [ -n "${UPGRADE_BACKUP}" ] && [ -x "${UPGRADE_BACKUP}" ]; then
      echo "==> Install failed; restoring previous binary from ${UPGRADE_BACKUP}..." >&2
      mv -f "${UPGRADE_BACKUP}" "${BIN_DIR}/statera"
    elif [ -n "${UPGRADE_BACKUP}" ]; then
      rm -f "${UPGRADE_BACKUP}"
    fi
  }
  trap cleanup EXIT HUP INT TERM

  EXISTING_BIN="0"
  if [ -x "${BIN_DIR}/statera" ]; then
    EXISTING_BIN="1"
    UPGRADE_BACKUP="${BIN_DIR}/statera.prev.$$"
    cp -p "${BIN_DIR}/statera" "${UPGRADE_BACKUP}"
  fi

  echo "==> Downloading ${ASSET_NAME} from ${RELEASE_BASE}..."
  download_https "${RELEASE_BASE}/${ASSET_NAME}" "${TMP_BIN}"

  if [ "${EXISTING_BIN}" = "1" ]; then
    echo "==> Existing installation detected; verifying upgrade via signed OTA manifest..."
    download_https "${RELEASE_BASE}/ota-manifest.json" "${TMP_META}"
    CUR_VER="$("${BIN_DIR}/statera" --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
    if [ -z "${CUR_VER}" ]; then
      echo "ERROR: Could not determine installed Statera version for anti-rollback verification." >&2
      exit 1
    fi
    MAJ="$(printf '%s' "${CUR_VER}" | cut -d. -f1 | sed 's/^0*\([0-9]\)/\1/')"
    MIN="$(printf '%s' "${CUR_VER}" | cut -d. -f2 | sed 's/^0*\([0-9]\)/\1/')"
    PAT="$(printf '%s' "${CUR_VER}" | cut -d. -f3 | sed 's/^0*\([0-9]\)/\1/')"
    MIN_SEQ="$(( ((MAJ * 1000 + MIN) * 1000 + PAT) * 10000 + 5000 ))"
    "${BIN_DIR}/statera" ota verify-manifest \
      --manifest "${TMP_META}" \
      --arch "${ARCH}" \
      --binary "${TMP_BIN}" \
      --min-seq "${MIN_SEQ}" >/dev/null
  else
    echo "==> Verifying fresh download against SHA256SUMS..."
    download_https "${RELEASE_BASE}/SHA256SUMS" "${TMP_META}"
    EXPECTED_SHA="$(awk -v f="${ASSET_NAME}" '$2 == f || $2 == ("*" f) || $2 == ("./" f) { print $1; exit }' "${TMP_META}")"
    if ! printf '%s' "${EXPECTED_SHA}" | grep -Eq '^[0-9a-fA-F]{64}$'; then
      echo "ERROR: Could not find valid SHA-256 checksum for '${ASSET_NAME}' in SHA256SUMS." >&2
      exit 1
    fi
    if command -v sha256sum >/dev/null 2>&1; then
      printf '%s  %s\n' "${EXPECTED_SHA}" "${TMP_BIN}" | sha256sum -c -
    elif command -v shasum >/dev/null 2>&1; then
      printf '%s  %s\n' "${EXPECTED_SHA}" "${TMP_BIN}" | shasum -a 256 -c -
    else
      echo "ERROR: sha256sum or shasum is required to verify the downloaded binary." >&2
      exit 1
    fi
  fi
  rm -f "${TMP_META}"

  chmod 0755 "${TMP_BIN}"
  # Atomic same-filesystem replacement
  mv -f "${TMP_BIN}" "${BIN_DIR}/statera"
  echo "==> Installed $("${BIN_DIR}/statera" --version)"

  ENROLL_PATH=""
  if [ ! -f "${DB_PATH}" ]; then
    if [ "${PROFILE}" = "hospitality" ]; then
      PROFILE="hospitality-starter"
    fi
    echo "==> Initializing Statera workspace (profile=${PROFILE}) at ${DB_PATH}..."
    if [ "${DEMO_MODE}" = "1" ]; then
      run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" seed-demo
      run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" module profile "${PROFILE}"
    else
      case "${PROFILE}" in
        *ngo*|*verein*|*community*|*nonprofit*) CHART_PRESET="de_skr42" ;;
        *university*|*lab*|*science*) CHART_PRESET="de_uni_drittmittel" ;;
        *manufacturing*|*property*|*estate*|*skr04*) CHART_PRESET="de_skr04" ;;
        *) CHART_PRESET="de_skr03" ;;
      esac
      run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" init \
        --name "${COMPANY}" --country "${COUNTRY}" --preset "${STATERA_PRESET:-${CHART_PRESET}}"
      run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" module profile "${PROFILE}"
      INVITE_JSON="$(run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" auth invite \
        --email "${OWNER_EMAIL}" --name "Owner" --role owner)"
      ENROLL_PATH="$(printf '%s\n' "${INVITE_JSON}" | sed -n 's/.*"enroll_path"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n1)"
    fi
  fi

  echo "==> Running statera doctor..."
  run_as_service_user "${BIN_DIR}/statera" --db "${DB_PATH}" doctor

  if [ ! -f "${ENV_FILE}" ]; then
    WEBHOOK_SECRET="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
    (umask 0077 && printf 'STATERA_WEBHOOK_SECRET=%s\nSTATERA_FISCAL_MODE=%s\nSTATERA_HOST_PORT=%s\n' \
      "${WEBHOOK_SECRET}" "${FISCAL_MODE}" "${PORT}" > "${ENV_FILE}")
  fi
  chmod 0600 "${ENV_FILE}"
  if [ "${MODE}" = "system" ]; then
    chown statera:statera "${ENV_FILE}"
  fi

  UNIT_PARENT="$(dirname "${UNIT_FILE}")"
  mkdir -p "${UNIT_PARENT}"
  if [ "${MODE}" = "system" ]; then
    cat > "${UNIT_FILE}" <<EOF
[Unit]
Description=Statera Local-First Operations OS
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=statera
Group=statera
UMask=0077
WorkingDirectory=${DATA_DIR}
EnvironmentFile=${ENV_FILE}
ExecStart=${BIN_DIR}/statera --db ${DB_PATH} serve --host 127.0.0.1 --port ${PORT} --fiscal-mode ${FISCAL_MODE}
Restart=on-failure
RestartSec=3
NoNewPrivileges=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=${DATA_DIR}
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictNamespaces=yes
RestrictRealtime=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
CapabilityBoundingSet=
AmbientCapabilities=
SystemCallArchitectures=native

[Install]
WantedBy=multi-user.target
EOF
  else
    cat > "${UNIT_FILE}" <<EOF
[Unit]
Description=Statera Local-First Operations OS
After=network-online.target

[Service]
Type=simple
UMask=0077
EnvironmentFile=${ENV_FILE}
ExecStart=${BIN_DIR}/statera --db ${DB_PATH} serve --host 127.0.0.1 --port ${PORT} --fiscal-mode ${FISCAL_MODE}
Restart=on-failure
RestartSec=3

[Install]
WantedBy=default.target
EOF
  fi

  SERVICE_STARTED="0"
  if [ "${MODE}" = "system" ]; then
    if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
      systemctl daemon-reload
      systemctl enable --now statera.service
      SERVICE_STARTED="1"
    fi
  else
    if command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
      systemctl --user daemon-reload
      systemctl --user enable statera.service
      systemctl --user restart statera.service
      SERVICE_STARTED="1"
    fi
  fi

  if [ "${SERVICE_STARTED}" = "1" ]; then
    READY="0"
    TRIES=0
    while [ "${TRIES}" -lt 20 ]; do
      if "${BIN_DIR}/statera" container healthcheck --port "${PORT}" >/dev/null 2>&1; then
        READY="1"
        break
      fi
      TRIES=$((TRIES + 1))
      sleep 1
    done
    if [ "${READY}" != "1" ]; then
      echo "ERROR: Statera service did not pass /up healthcheck on port ${PORT} within 20s." >&2
      exit 1
    fi
  fi

  INSTALL_SUCCESS="1"
  echo ""
  if [ "${SERVICE_STARTED}" = "1" ]; then
    echo "Statera is running at: http://localhost:${PORT}"
  else
    echo "Statera binary installed at ${BIN_DIR}/statera (systemd unavailable in this session)."
    echo "Start manually with:"
    echo "  set -a && . \"${ENV_FILE}\" && set +a && \"${BIN_DIR}/statera\" --db \"${DB_PATH}\" serve --host 127.0.0.1 --port ${PORT} --fiscal-mode ${FISCAL_MODE}"
  fi
  echo "  Use http://localhost:${PORT} (not 127.0.0.1) so browser Passkeys work natively."

  if [ -n "${ENROLL_PATH}" ]; then
    echo ""
    echo "Owner Passkey Enrollment Link (open once in your browser):"
    echo "  http://localhost:${PORT}${ENROLL_PATH}"
  fi

  case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
      echo ""
      echo "NOTE: ${BIN_DIR} is not in your PATH. Add this to your shell profile:"
      echo "  export PATH=\"${BIN_DIR}:\${PATH}\""
      ;;
  esac
}

main "$@"
