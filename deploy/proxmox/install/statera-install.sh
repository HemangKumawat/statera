#!/usr/bin/env bash
# Copyright (c) 2026 Statera Contributors
# License: MIT OR Apache-2.0 | https://github.com/HemangKumawat/statera/blob/main/LICENSE
# Source: https://github.com/HemangKumawat/statera

source /dev/stdin <<<"$FUNCTIONS_FILE_PATH"
color
verb_ip6
catch_errors
setting_up_container
network_check
update_os

msg_info "Installing minimal prerequisites"
$STD apt-get install -y --no-install-recommends ca-certificates curl jq
msg_ok "Installed prerequisites"

REPO="${STATERA_REPO:-HemangKumawat/statera}"
case "$(uname -m)" in
  x86_64|amd64) ARCH="amd64" ;;
  aarch64|arm64) ARCH="arm64" ;;
  *)
    msg_error "Unsupported architecture: $(uname -m)"
    exit 1
    ;;
esac

msg_info "Downloading latest Statera static binary (${ARCH})"
RELEASE="$(curl --proto '=https' --tlsv1.2 -fsSL "https://api.github.com/repos/${REPO}/releases/latest" | jq -r '.tag_name // empty' | sed 's/^v//')"
if [[ -z "${RELEASE}" ]]; then
  RELEASE="0.16.0"
fi
BASE_URL="https://github.com/${REPO}/releases/download/v${RELEASE}"
ASSET="statera-linux-${ARCH}"
TMP_BIN="/usr/local/bin/statera.tmp.$$"
TMP_SUMS="/tmp/statera-sha256sums.$$"

curl --proto '=https' --tlsv1.2 -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_BIN}"
curl --proto '=https' --tlsv1.2 -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMP_SUMS}"
EXPECTED_SHA="$(awk -v f="${ASSET}" '$2 == f || $2 == ("*" f) || $2 == ("./" f) { print $1; exit }' "${TMP_SUMS}")"
if ! printf '%s' "${EXPECTED_SHA}" | grep -Eq '^[0-9a-fA-F]{64}$'; then
  rm -f "${TMP_BIN}" "${TMP_SUMS}"
  msg_error "Missing valid SHA-256 digest for ${ASSET} in SHA256SUMS"
  exit 1
fi
printf '%s  %s\n' "${EXPECTED_SHA}" "${TMP_BIN}" | sha256sum -c - >/dev/null
chmod 0755 "${TMP_BIN}"
mv -f "${TMP_BIN}" /usr/local/bin/statera
rm -f "${TMP_SUMS}"
msg_ok "Installed Statera v${RELEASE}"

msg_info "Creating statera user, data directory, and configuration"
if ! id -u statera >/dev/null 2>&1; then
  useradd --system --user-group --home-dir /var/lib/statera --no-create-home --shell /usr/sbin/nologin statera
fi
mkdir -p /var/lib/statera /etc/statera
chown statera:statera /var/lib/statera
chmod 0700 /var/lib/statera
chown root:statera /etc/statera
chmod 0750 /etc/statera

if [[ ! -f /etc/statera/statera.env ]]; then
  WEBHOOK_SECRET="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
  (umask 0077 && cat > /etc/statera/statera.env <<EOF
STATERA_WEBHOOK_SECRET=${WEBHOOK_SECRET}
STATERA_FISCAL_MODE=de_prod
EOF
  )
  chown statera:statera /etc/statera/statera.env
  chmod 0600 /etc/statera/statera.env
fi

if [[ ! -f /var/lib/statera/statera.db ]]; then
  runuser -u statera -- /usr/local/bin/statera --db /var/lib/statera/statera.db init \
    --name "${STATERA_COMPANY:-My Company GmbH}" \
    --country "${STATERA_COUNTRY:-DE}" \
    --preset de_skr03 >/dev/null
  runuser -u statera -- /usr/local/bin/statera --db /var/lib/statera/statera.db module profile minimal-books >/dev/null
  (umask 0077 && runuser -u statera -- /usr/local/bin/statera --db /var/lib/statera/statera.db auth invite \
    --email "${STATERA_OWNER_EMAIL:-owner@statera.local}" \
    --name "Owner" \
    --role owner > /var/lib/statera/first-boot-invite.json)
  chown statera:statera /var/lib/statera/first-boot-invite.json
  chmod 0600 /var/lib/statera/first-boot-invite.json
fi
printf '%s\n' "${RELEASE}" > /var/lib/statera/.version
chown statera:statera /var/lib/statera/.version
msg_ok "Configured Statera workspace"

msg_info "Creating hardened systemd service"
cat > /etc/systemd/system/statera.service <<'EOF'
[Unit]
Description=Statera Local-First Operations OS
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=statera
Group=statera
UMask=0077
WorkingDirectory=/var/lib/statera
EnvironmentFile=/etc/statera/statera.env
ExecStart=/usr/local/bin/statera --db /var/lib/statera/statera.db serve --host 127.0.0.1 --port 8432 --fiscal-mode de_prod
Restart=on-failure
RestartSec=3
NoNewPrivileges=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=/var/lib/statera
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

systemctl daemon-reload
systemctl enable -q --now statera.service
msg_ok "Created and started Statera service"

motd_ssh
customize
cleanup_lxc
