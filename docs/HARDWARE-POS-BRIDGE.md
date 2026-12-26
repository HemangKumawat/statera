# Statera Local POS Hardware Bridge (`pos_hardware_bridge.py`)

Zero-dependency Python 3 loopback companion (`127.0.0.1:9435`) connecting Statera POS to physical German restaurant hardware:
- **80mm ESC/POS thermal receipt & kitchen printers** (Epson TM-T88 series, Star TSP100 in ESC/POS mode) over LAN TCP `:9100` or direct USB `/dev/usb/lp*`
- **RJ12 cash drawers** driven through the receipt printer's DK port (`ESC p 0 25 250`)
- **German ZVT TCP/IP EC card terminals** (Ingenico, Verifone, CCV, PAX) over LAN TCP `:20007` (`06 01` Authorization with 6-byte BCD Euro cents and EUR `0978`)

---

## 1. Security Model & Defaults

1. **Loopback-only HTTP listener:** Binds `127.0.0.1:9435` by default. Never expose port `9435` to guest Wi-Fi or the public internet.
2. **Mandatory HMAC-SHA256 authentication:** Every `POST /` call requires `X-Statera-Signature: sha256=<hex>` verified in constant time against `STATERA_WEBHOOK_SECRET` (minimum 16 characters). Missing or invalid signatures return HTTP `403`, and the bridge refuses to start without a valid secret.
3. **RFC1918 / loopback hardware restriction:** All LAN printer and ZVT sockets reject public IP addresses, cloud metadata ranges (`169.254.0.0/16`), and unpinned hostnames. Only literal `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, and `::1` addresses are accepted.
4. **USB device allowlist:** USB printing is restricted to real character devices matching `/dev/usb/lp[0-9]{1,2}` with symlinks rejected.
5. **Safe dry-run default:** Requests default to `dry_run: true` and return hex previews without touching hardware. Physical printing, drawer opening, or card-terminal authorization executes **only** when both `dry_run: false` is sent **and** `STATERA_POS_BRIDGE_LIVE=1` is set in the bridge host environment.

---

## 2. Hardware Setup for German Restaurants

### A. Thermal Receipt & Kitchen Printers (Epson TM-T88 / Star TSP100)
- **LAN TCP `:9100` (recommended):** Assign each printer a static DHCP reservation in your POS VLAN (for example, `192.168.50.21` bar receipt printer, `192.168.50.22` hot kitchen printer) and verify port `9100/tcp` is open on the printer.
- **Star TSP100 note:** Enable **ESC/POS emulation mode** in the Star Configuration Utility or Web UI so native `ESC t 19` (CP858), `GS ( k` QR codes, and `GS V 66 0` partial cuts render identically to Epson TM-T88.
- **USB `/dev/usb/lp0`:** Add the bridge service user to the `lp` group (`usermod -aG lp statera-pos`) and optionally pin a udev symlink rule if multiple USB printers are attached. Do not attach the same USB device to CUPS simultaneously.
- **German character & KassenSichV compliance:** The bridge initializes each job with `ESC @` followed by `ESC t 19` (codepage CP858 for `€` and `äöüÄÖÜß`), prints exact integer-cent 7% / 19% VAT tables, TSE serial/transaction/signature lines, and a native `GS ( k` Model 2 QR code (`V0;...`).

### B. RJ12 Cash Drawer
- Plug the cash drawer's RJ12 cable into the **DK (Drawer Kick)** port on the back of the receipt printer.
- Trigger standalone drawer kicks via `"action": "open_drawer"`, or append the kick automatically to cash receipts by passing `"open_drawer": true` on `"action": "print_receipt"`.

### C. German ZVT TCP/IP EC Card Terminal
- Enable **ZVT over TCP/IP** on the terminal menu (standard port `20007`) and assign a static IP in the POS VLAN (for example, `192.168.50.30`).
- Confirm the terminal's cash-register pairing / registration mode with your payment acquirer (TeleCash, Payone, Nexi, Hobex, VR Payment) during first commissioning.
- Amounts are sent in exact Euro cents (`amount_minor: 1250` -> `12,50 €` -> 6-byte BCD `000000001250`, currency `49 09 78`).

---

## 3. Running with systemd

Create `/etc/statera/pos-bridge.env` (`chmod 0600`, owned by `statera-pos`):

```ini
STATERA_WEBHOOK_SECRET=replace-with-32-byte-random-hex-secret
POS_BRIDGE_HOST=127.0.0.1
POS_BRIDGE_PORT=9435
# Leave at 0 until dry-run payloads are verified; set to 1 to arm live hardware:
STATERA_POS_BRIDGE_LIVE=0
```

Create `/etc/systemd/system/statera-pos-bridge.service`:

```ini
[Unit]
Description=Statera Local POS Hardware Bridge
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=statera-pos
Group=lp
EnvironmentFile=/etc/statera/pos-bridge.env
ExecStart=/usr/bin/python3 /opt/statera/deploy/bridges/pos_hardware_bridge.py
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
CapabilityBoundingSet=
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX

[Install]
WantedBy=multi-user.target
```

Enable and verify:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now statera-pos-bridge.service
curl -sS http://127.0.0.1:9435/health
```

---

## 4. Firewall & POS VLAN Isolation

Keep POS printers and EC terminals on a dedicated non-guest VLAN (for example `VLAN 50 — 192.168.50.0/24`):

| Direction | Source | Destination | Port | Action |
|---|---|---|---|---|
| Host -> Receipt/Kitchen Printers | Statera host (`192.168.50.10`) | Printers (`192.168.50.20-29`) | `9100/tcp` | Allow |
| Host -> ZVT EC Terminals | Statera host (`192.168.50.10`) | Terminals (`192.168.50.30-39`) | `20007/tcp` | Allow |
| ZVT EC Terminals -> Acquirer | Terminals (`192.168.50.30-39`) | Acquirer host only | Acquirer TLS port | Allow |
| Guest Wi-Fi -> POS VLAN | Guest VLAN | `192.168.50.0/24` | Any | **Drop** |
| Printers -> Internet | Printers (`192.168.50.20-29`) | WAN | Any | **Drop** |

Example `nftables` host egress guard on the POS Linux box:

```nft
table inet statera_pos_egress {
  chain output {
    type filter hook output priority 0;
    ip daddr 192.168.50.20-192.168.50.29 tcp dport 9100 accept
    ip daddr 192.168.50.30-192.168.50.39 tcp dport 20007 accept
  }
}
```

---

## 5. HTTP API Quick Reference

All `POST /` requests must carry `X-Statera-Signature: sha256=<hmac_sha256_hex>`.

- **`GET /health`** — Loopback liveness check (`live_armed`, `secret_configured`, supported `actions`).
- **`POST /` (`action: "print_receipt"`)** — Renders 80mm CP858 KassenSichV receipt with 7%/19% VAT table, TSE footer, `GS ( k` QR code, `GS V 66 0` cut, and optional `open_drawer: true`.
- **`POST /` (`action: "print_kitchen"`)** — Renders large-font station/table kitchen or bar ticket with modifiers and notes.
- **`POST /` (`action: "open_drawer"`)** — Sends standalone `ESC p 0 25 250` cash-drawer pulse via printer TCP or USB.
- **`POST /` (`action: "zvt_authorize"`)** — Sends ZVT `06 01` authorization APDU for `amount_minor` Euro cents (`1250` = `12,50 €`).

### Signed Dry-Run Smoke Test

```bash
BODY='{"action":"zvt_authorize","host":"192.168.50.30","port":20007,"amount_minor":1250,"dry_run":true}'
SIG=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac "$STATERA_WEBHOOK_SECRET" | awk '{print $2}')
curl -sS -X POST http://127.0.0.1:9435/ \
  -H "Content-Type: application/json" \
  -H "X-Statera-Signature: sha256=${SIG}" \
  -d "$BODY"
```

Once dry-run outputs match your hardware IPs and receipt layout, set `STATERA_POS_BRIDGE_LIVE=1` in `/etc/statera/pos-bridge.env`, restart `statera-pos-bridge.service`, and send `"dry_run": false` for live operation.
