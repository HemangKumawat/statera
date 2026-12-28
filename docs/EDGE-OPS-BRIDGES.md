# Statera Edge Ops Hardware Bridge Runbook

`deploy/bridges/edge_ops_bridge.py` is a zero-dependency Python 3 stdlib loopback sidecar (`127.0.0.1:9436`) connecting Statera's venue operations to local LAN hardware without exposing hardware credentials to public networks or adding third-party runtime packages.

Supported LAN hardware adapters:
- **Frigate NVR** (`frigate_events`, `frigate_legal_hold`) — local OpenVINO/Coral CCTV event queries and legal-hold retention lock.
- **UniFi Network / Protect** (`unifi_site_health`, `unifi_guest_wifi`) — site health probes and guest SSID toggle.
- **FRITZ!Box TR-064** (`fritz_tr064_guest_wlan`) — genuine AVM TR-064 SOAP `WLANConfiguration3:GetInfo` and `SetEnable` on port `49000` / `49443`.
- **PiKVM / JetKVM** (`kvm_info`, `kvm_atx_power`) — hardware health inspection and guarded ATX power control (`on`, `off`, `off_hard`, `reset_hard`).

---

## 1. Security Model & Guardrails

1. **Loopback-only listener:** Binds `127.0.0.1:9436` by default so only local Statera processes on the same host can call it.
2. **Mandatory HMAC-SHA256 authentication:** Every `POST` request requires a valid `X-Statera-Signature: sha256=<hex>` header checked in constant time against `STATERA_WEBHOOK_SECRET`. The bridge refuses to start if `STATERA_WEBHOOK_SECRET` is unset or shorter than 16 bytes.
3. **Strict local-LAN allowlist (SSRF protection):** `validate_lan_target_url()` accepts only `http://` and `https://` targets resolving to loopback (`127.0.0.0/8`, `::1`), RFC1918 private LAN (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), or CGNAT / Tailscale (`100.64.0.0/10`). Cloud metadata (`169.254.169.254`), link-local ranges, public Internet IPs, embedded URL credentials, and upstream HTTP redirects are rejected unconditionally.
4. **Safe `dry_run` default on every mutation:** `frigate_legal_hold`, `unifi_guest_wifi`, `fritz_tr064_guest_wlan` (`SetEnable`), and `kvm_atx_power` default to `dry_run=True` and return an exact request preview without touching hardware. Live mutation requires BOTH `"dry_run": false` in the signed request AND `STATERA_EDGE_BRIDGE_LIVE=1` in the bridge environment.
5. **Double arming on KVM ATX power:** Live `kvm_atx_power` additionally requires `STATERA_EDGE_KVM_POWER_ARMED=1` and accepts only the four allowlisted actions (`on`, `off`, `off_hard`, `reset_hard`).

---

## 2. DSGVO Camera VLAN Isolation Checklist

Before connecting Frigate NVR to Statera in German or EU commercial venues:

- **Dedicated Camera VLAN (Zero WAN Egress):** Place IP cameras (Reolink/Axis/etc.) on an isolated VLAN (for example `VLAN 30`, `10.30.0.0/24`) with a firewall rule dropping all forwarded traffic to WAN, Guest Wi-Fi, and POS VLANs. Allow only RTSP/ONVIF streams to the local Frigate host.
- **Disable Cloud & P2P Relays:** Turn off vendor UID/P2P cloud services, UPnP, and automatic external firmware check-ins on every camera.
- **Zero Audio Recording:** Disable camera microphones in hardware/firmware and strip audio tracks in Frigate (`-an`) to comply with German `§ 201 StGB` and DSGVO data minimization.
- **Hardware Privacy Masks & Zone Limits:** Apply firmware-level privacy masks over public sidewalks, neighboring entrances, and staff-only areas (break rooms, locker areas, workstations).
- **Rolling Purge + Legal Hold:** Configure short automatic clip retention in Frigate (typically 48–72 hours for hospitality/retail premises) and use `frigate_legal_hold` (`POST /api/events/<id>/retain`) only for documented incidents, paired with Statera's viewing audit log.
- **Mandatory Signage & Documentation:** Post visible `Art. 13 DSGVO` CCTV notices at every monitored entrance and maintain a processing record (VVT) plus retention schedule before enabling recording.

---

## 3. Hardware Adapter Setup

### Frigate NVR
- Run Frigate on the local edge host with its API bound to a private LAN or loopback IP (for example `http://10.30.0.10:5000`).
- Actions:
  - `frigate_events`: `{"action":"frigate_events","base_url":"http://10.30.0.10:5000","camera":"entrance","limit":20}`
  - `frigate_legal_hold`: `{"action":"frigate_legal_hold","base_url":"http://10.30.0.10:5000","event_id":"1735000001.123-abc","dry_run":false}`

### UniFi Network / Protect
- Create a dedicated local-only API key in UniFi Network Settings -> Control Plane -> Integrations (or a restricted local operator role).
- Set `unifi_os: true` (default) for UDM / Cloud Key Gen2+ (`/proxy/network/api/...`) or `unifi_os: false` for standalone UniFi Network Application (`/api/...`).
- Keep Guest Wi-Fi on an isolated guest VLAN with AP client isolation enabled and POS/Camera VLANs blocked at the gateway firewall.
- Actions:
  - `unifi_site_health`: `{"action":"unifi_site_health","base_url":"https://192.168.1.1","site":"default"}`
  - `unifi_guest_wifi`: `{"action":"unifi_guest_wifi","base_url":"https://192.168.1.1","site":"default","wlan_id":"65a1b2c3d4e5f607","enabled":true,"dry_run":false}`

### FRITZ!Box TR-064 (Guest WLAN)
- In FRITZ!OS: **Heimnetz -> Netzwerk -> Netzwerkeinstellungen** -> enable **Zugriff für Anwendungen zulassen** (TR-064).
- Create a dedicated local FRITZ!Box user (**System -> FRITZ!Box-Benutzer**) with only **FRITZ!Box Einstellungen** permission and strong credentials stored in the 0600 bridge env file.
- Standard ports: `49000` (HTTP on isolated management LAN) or `49443` (HTTPS; recommended with local CA bundle in `STATERA_EDGE_CA_BUNDLE`).
- Actions:
  - Read status: `{"action":"fritz_tr064_guest_wlan","base_url":"https://192.168.178.1:49443","operation":"get_info"}`
  - Toggle Guest WLAN (`WLANConfiguration:3`): `{"action":"fritz_tr064_guest_wlan","base_url":"https://192.168.178.1:49443","operation":"set_enable","enabled":false,"dry_run":false}`

### PiKVM / JetKVM
- Place the IP-KVM on a dedicated out-of-band management VLAN or Tailscale subnet (`100.64.0.0/10`) and create a dedicated operator account.
- Keep `STATERA_EDGE_KVM_POWER_ARMED=0` during normal operations so ATX power cycling remains preview-only unless explicitly armed for maintenance windows.
- Actions:
  - Inspect health: `{"action":"kvm_info","base_url":"https://100.64.0.25"}`
  - ATX power (allowlisted `on|off|off_hard|reset_hard`): `{"action":"kvm_atx_power","base_url":"https://100.64.0.25","power_action":"on","dry_run":false}`

---

## 4. Environment Variables

Store secrets in `/etc/statera/edge-ops-bridge.env` (`chmod 0600`, owned by `root:statera`).

| Variable | Required | Default | Purpose |
|---|---|---|---|
| `STATERA_WEBHOOK_SECRET` | **Yes** | *(none)* | Shared HMAC-SHA256 secret (>= 16 bytes, `openssl rand -hex 32`). Bridge refuses to start if unset or short. |
| `EDGE_OPS_BRIDGE_HOST` | No | `127.0.0.1` | Loopback bind address. |
| `EDGE_OPS_BRIDGE_PORT` | No | `9436` | Loopback bind port. |
| `STATERA_EDGE_BRIDGE_LIVE` | No | `0` | Must be `1` (plus `"dry_run": false`) to execute live LAN mutations. |
| `STATERA_EDGE_KVM_POWER_ARMED` | No | `0` | Must be `1` (together with `STATERA_EDGE_BRIDGE_LIVE=1` and `"dry_run": false`) to execute live `kvm_atx_power`. |
| `STATERA_EDGE_CA_BUNDLE` | No | system CAs | Path to local LAN CA bundle PEM for HTTPS UniFi / FRITZ!Box / PiKVM targets. |
| `EDGE_OPS_HTTP_TIMEOUT_S` | No | `10.0` | Upstream LAN HTTP timeout in seconds (clamped `1..30`). |
| `STATERA_FRIGATE_URL` / `STATERA_FRIGATE_TOKEN` | No | *(none)* | Default Frigate LAN base URL and optional bearer token. |
| `STATERA_UNIFI_URL` / `STATERA_UNIFI_API_KEY` | No | *(none)* | Default UniFi LAN base URL and API key. |
| `STATERA_FRITZ_URL` / `STATERA_FRITZ_USER` / `STATERA_FRITZ_PASSWORD` | No | *(none)* | Default FRITZ!Box TR-064 URL and Digest Auth credentials. |
| `STATERA_KVM_URL` / `STATERA_KVM_USER` / `STATERA_KVM_PASSWORD` / `STATERA_KVM_TOKEN` | No | *(none)* | Default PiKVM / JetKVM LAN URL and credentials. |

---

## 5. Systemd Service Unit

Install `/etc/systemd/system/statera-edge-ops-bridge.service`:

```ini
[Unit]
Description=Statera Edge Ops Hardware Bridge (Loopback Only)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=statera
Group=statera
EnvironmentFile=/etc/statera/edge-ops-bridge.env
ExecStart=/usr/bin/python3 -B /opt/statera/deploy/bridges/edge_ops_bridge.py
Restart=on-failure
RestartSec=3

# Hardening
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=strict
ProtectHome=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6
LockPersonality=yes
MemoryDenyWriteExecute=yes

[Install]
WantedBy=multi-user.target
```

Enable and verify:

```bash
sudo install -m 0600 -o root -g statera /dev/null /etc/statera/edge-ops-bridge.env
sudo systemctl daemon-reload
sudo systemctl enable --now statera-edge-ops-bridge.service
curl -s http://127.0.0.1:9436/health
```

---

## 6. Verification

Run the bridge test suite without leaving bytecode caches:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 -B -m unittest deploy/bridges/test_edge_ops_bridge.py
```

Verify a signed `dry_run` preview against a running local bridge:

```bash
BODY='{"action":"fritz_tr064_guest_wlan","base_url":"http://192.168.178.1:49000","operation":"set_enable","enabled":false}'
SIG="sha256=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac "$STATERA_WEBHOOK_SECRET" | awk '{print $2}')"
curl -s -X POST http://127.0.0.1:9436/ \
  -H "Content-Type: application/json" \
  -H "X-Statera-Signature: $SIG" \
  -d "$BODY"
```
