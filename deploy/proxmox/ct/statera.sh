#!/usr/bin/env bash
_cs_boot="${COMMUNITY_SCRIPTS_CORE_DIR:-$(dirname "${BASH_SOURCE[0]}")/../../core}/core/build.func"
source "$_cs_boot" 2>/dev/null || source <(curl -fsSL "${COMMUNITY_SCRIPTS_CORE_URL:-https://raw.githubusercontent.com/community-scripts/core/main}/core/build.func")
# Copyright (c) 2026 Statera Contributors
# License: MIT OR Apache-2.0 | https://github.com/HemangKumawat/statera/blob/main/LICENSE
# Source: https://github.com/HemangKumawat/statera

APP="Statera"
var_tags="${var_tags:-erp;accounting;crm}"
var_cpu="${var_cpu:-1}"
var_ram="${var_ram:-512}"
var_disk="${var_disk:-4}"
var_os="${var_os:-debian}"
var_version="${var_version:-13}"
var_arm64="${var_arm64:-yes}"
var_unprivileged="${var_unprivileged:-1}"

header_info "$APP"
variables
color
catch_errors

function update_script() {
  header_info
  check_container_storage
  check_container_resources
  if [[ ! -f /etc/systemd/system/statera.service || ! -x /usr/local/bin/statera ]]; then
    msg_error "No ${APP} Installation Found!"
    exit 1
  fi

  local repo="HemangKumawat/statera"
  local arch="amd64"
  case "$(uname -m)" in
    x86_64|amd64) arch="amd64" ;;
    aarch64|arm64) arch="arm64" ;;
    *)
      msg_error "Unsupported architecture: $(uname -m)"
      exit 1
      ;;
  esac

  local release
  release="$(curl --proto '=https' --tlsv1.2 -fsSL "https://api.github.com/repos/${repo}/releases/latest" | jq -r '.tag_name // empty' | sed 's/^v//')"
  if [[ -z "${release}" ]]; then
    msg_error "Failed to determine latest ${APP} release version."
    exit 1
  fi

  local current
  current="$(/usr/local/bin/statera --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
  if [[ "${release}" == "${current}" ]]; then
    msg_ok "No update required. ${APP} is already at v${release}"
    exit 0
  fi

  local base_url="https://github.com/${repo}/releases/download/v${release}"
  local tmp_bin="/usr/local/bin/statera.tmp.$$"
  local tmp_manifest="/tmp/statera-ota-manifest.$$.json"
  trap 'rm -f "${tmp_bin}" "${tmp_manifest}"' RETURN

  msg_info "Downloading and verifying ${APP} v${release} (${arch})"
  curl --proto '=https' --tlsv1.2 -fsSL "${base_url}/statera-linux-${arch}" -o "${tmp_bin}"
  curl --proto '=https' --tlsv1.2 -fsSL "${base_url}/ota-manifest.json" -o "${tmp_manifest}"

  local maj min pat min_seq
  IFS=. read -r maj min pat <<< "${current}"
  min_seq="$(( ((10#${maj} * 1000 + 10#${min}) * 1000 + 10#${pat}) * 10000 + 5000 ))"
  /usr/local/bin/statera ota verify-manifest \
    --manifest "${tmp_manifest}" \
    --arch "${arch}" \
    --binary "${tmp_bin}" \
    --min-seq "${min_seq}" >/dev/null
  chmod 0755 "${tmp_bin}"
  msg_ok "Verified ${APP} v${release} signed release manifest"

  msg_info "Stopping ${APP} service"
  systemctl stop statera.service
  msg_ok "Stopped ${APP} service"

  mv -f "${tmp_bin}" /usr/local/bin/statera
  printf '%s\n' "${release}" > /var/lib/statera/.version
  chown statera:statera /var/lib/statera/.version

  msg_info "Starting ${APP} service"
  systemctl start statera.service
  /usr/local/bin/statera container healthcheck --port 8432 >/dev/null
  msg_ok "Started ${APP} v${release}"
  msg_ok "Updated successfully!"
  exit 0
}

start
build_container
description

msg_ok "Completed successfully!\n"
echo -e "${CREATING}${GN}${APP} setup has been successfully initialized!${CL}"
echo -e "${INFO}${YW}Access it using the following URL (use HTTPS reverse proxy or localhost tunnel for Passkeys):${CL}"
echo -e "${GATEWAY}${BGN}http://${IP}:8432${CL}"
