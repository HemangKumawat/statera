#!/bin/sh
# Post-install setup for Statera Linux packages (.deb, .rpm, .pkg.tar.zst, .apk)
set -eu

if command -v systemd-sysusers >/dev/null 2>&1; then
  systemd-sysusers /usr/lib/sysusers.d/statera.conf >/dev/null 2>&1 || true
fi

if ! id -u statera >/dev/null 2>&1; then
  if command -v useradd >/dev/null 2>&1; then
    useradd --system --user-group --home-dir /var/lib/statera --no-create-home --shell /usr/sbin/nologin statera
  elif command -v adduser >/dev/null 2>&1; then
    adduser -S -D -H -h /var/lib/statera -s /sbin/nologin statera >/dev/null 2>&1 || true
  fi
fi

if command -v systemd-tmpfiles >/dev/null 2>&1; then
  systemd-tmpfiles --create /usr/lib/tmpfiles.d/statera.conf >/dev/null 2>&1 || true
fi

mkdir -p /var/lib/statera /etc/statera
chmod 0700 /var/lib/statera
chmod 0750 /etc/statera
if id -u statera >/dev/null 2>&1; then
  chown statera:statera /var/lib/statera
  chown root:statera /etc/statera
fi

ENV_FILE="/etc/statera/statera.env"
if [ ! -f "${ENV_FILE}" ]; then
  WEBHOOK_SECRET="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
  (
    umask 0077
    printf 'STATERA_WEBHOOK_SECRET=%s\nSTATERA_FISCAL_MODE=de_prod\nSTATERA_HOST_PORT=8432\n' \
      "${WEBHOOK_SECRET}" > "${ENV_FILE}"
  )
  chmod 0600 "${ENV_FILE}"
  if id -u statera >/dev/null 2>&1; then
    chown statera:statera "${ENV_FILE}"
  fi
fi

if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  systemctl daemon-reload >/dev/null 2>&1 || true
fi

echo "Statera installed."
echo "Initialize your workspace and enable the service:"
echo "  sudo -u statera statera --db /var/lib/statera/statera.db init --name 'My Company GmbH' --country DE"
echo "  sudo -u statera statera --db /var/lib/statera/statera.db auth invite --email owner@statera.local --name Owner --role owner"
echo "  sudo systemctl enable --now statera.service"
