# Self-Hosting Statera in Production (`v0.17.0`)

This guide takes you from a blank Linux host to a hardened, HTTPS-enabled, automatically backed-up Statera deployment in under 10 minutes.

- **Official Multi-Arch Image:** `ghcr.io/hemangkumawat/statera:0.17.0` (`linux/amd64` + `linux/arm64`)
- **Container Posture:** `FROM scratch` (zero OS packages, zero shell, 0 CVEs), non-root `UID/GID 1000:1000`, `read_only: true`, `cap_drop: ALL`, `no-new-privileges:true`.
- **Default Storage:** Embedded SQLite WAL at `/storage/statera.db` (single portable directory).

---

## 1. Bind-Mount Permissions (`UID 1000:1000`)

Because the distroless `FROM scratch` container runs strictly as non-root `1000:1000` (and has no root entrypoint to `chown` at runtime), create and own your host data directory **before** starting Docker or Podman:

```bash
sudo mkdir -p /srv/statera/storage /srv/statera/backups
sudo chown -R 1000:1000 /srv/statera/storage
sudo chmod 0750 /srv/statera/storage
```

> **Tip:** If you use a named Docker volume (`statera_storage:/storage`), Docker initializes it with the image's `1000:1000` ownership automatically. For host bind mounts (`/srv/statera/storage:/storage`), always run the `chown 1000:1000` command above first.

---

## 2. Production `docker-compose.yml` & `.env`

Generate strong secrets first (store the backup recovery key offline, **never** inside `/srv/statera/storage`):

```bash
# 1. Generate webhook HMAC secret
openssl rand -hex 32

# 2. Generate a hybrid backup keypair using the age-keygen binary inside the image
docker run --rm --entrypoint /usr/bin/age-keygen ghcr.io/hemangkumawat/statera:0.17.0 > ~/statera-backup.key
chmod 0600 ~/statera-backup.key
# Copy the `# public key: age1...` line into STATERA_BACKUP_RECIPIENT below, then store ~/statera-backup.key offline!
```

Create `.env` (`chmod 0600 .env`):

```dotenv
STATERA_IMAGE=ghcr.io/hemangkumawat/statera:0.17.0
TZ=Europe/Berlin
STATERA_COMPANY=Muster GmbH
STATERA_COUNTRY=DE
STATERA_PROFILE=minimal-books
STATERA_FISCAL_MODE=de_prod

# Public HTTPS origin (REQUIRED in de_prod for Passkeys/WebAuthn & CSRF protection)
STATERA_PUBLIC_URL=https://ops.example.de

# Reverse-proxy trust (set to 1 ONLY behind a reverse proxy you control)
STATERA_TRUST_PROXY=1
# Comma-separated trusted proxy IPs (or CIDR / bridge subnet if your proxy runs in Docker)
STATERA_TRUSTED_PROXY_IPS=127.0.0.1,::1

# Strong 32-byte hex HMAC secret (REQUIRED)
STATERA_WEBHOOK_SECRET=replace-with-64-hex-chars-from-openssl-rand-hex-32

# Optional public encryption key for automated encrypted backups
STATERA_BACKUP_RECIPIENT=
```

Production `docker-compose.yml`:

```yaml
services:
  statera:
    image: ${STATERA_IMAGE:-ghcr.io/hemangkumawat/statera:0.17.0}
    container_name: statera
    user: "1000:1000"
    restart: unless-stopped
    read_only: true
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges:true
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=64m
    ports:
      - "127.0.0.1:8432:8080"
    env_file:
      - .env
    environment:
      PORT: "8080"
      STATERA_DB: /storage/statera.db
    volumes:
      - /srv/statera/storage:/storage
    healthcheck:
      test: ["CMD", "/usr/local/bin/statera", "container", "healthcheck"]
      interval: 15s
      timeout: 3s
      retries: 3
```

Start and verify:
```bash
docker compose up -d
docker compose ps
docker exec statera /usr/local/bin/statera --db /storage/statera.db verify --json
```

---

## 3. Reverse Proxy & TLS (Copy-Paste Configs)

Statera requires HTTPS in `de_prod` for browser Passkeys (WebAuthn) and `; Secure` session cookies. Always set:
- `STATERA_PUBLIC_URL=https://ops.example.de`
- `STATERA_TRUST_PROXY=1`
- `STATERA_TRUSTED_PROXY_IPS` matching the exact peer IP(s) or trusted proxy CIDR of your reverse proxy (if your proxy runs on the same host and forwards to `127.0.0.1:8432`, loopback `127.0.0.1,::1` is trusted by default; if your proxy runs in another container, include its exact container IP or Docker bridge network).

> **Important:** In `de_prod`, Statera strictly validates `Origin`, `X-Forwarded-Proto`, and `STATERA_PUBLIC_URL` on every state-changing request and WebAuthn ceremony. Never expose raw port `8080` directly to the public internet without TLS.

### Option A: Caddy (Automatic Let's Encrypt TLS — Recommended)
```caddyfile
ops.example.de {
    encode zstd gzip
    reverse_proxy 127.0.0.1:8432 {
        header_up Host {host}
        header_up X-Forwarded-Proto {scheme}
        header_up X-Forwarded-Host {host}
        flush_interval -1
    }
}
```
*(Note: `flush_interval -1` ensures instant Server-Sent Events `/api/v2/live` streaming.)*

### Option B: Nginx
```nginx
server {
    listen 443 ssl http2;
    server_name ops.example.de;

    ssl_certificate     /etc/letsencrypt/live/ops.example.de/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/ops.example.de/privkey.pem;
    ssl_protocols       TLSv1.3;

    client_max_body_size 16M;

    location / {
        proxy_pass http://127.0.0.1:8432;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-Host $host;
        proxy_buffering off;
        proxy_read_timeout 3600s;
    }
}
```

### Option C: Traefik (Docker Labels)
Add these labels to the `statera` service when sharing a private Docker proxy network (`proxy`) — and set `STATERA_TRUSTED_PROXY_IPS` to your Traefik container IP or subnet:
```yaml
    labels:
      - "traefik.enable=true"
      - "traefik.http.routers.statera.rule=Host(`ops.example.de`)"
      - "traefik.http.routers.statera.entrypoints=websecure"
      - "traefik.http.routers.statera.tls.certresolver=letsencrypt"
      - "traefik.http.services.statera.loadbalancer.server.port=8080"
```

### Option D: Private LAN / Team Passkeys via Tailscale Serve (Zero Public Ports)
Browsers reject Passkeys on raw LAN IP addresses (such as `http://192.168.1.50:8432`). If your team operates privately over Tailscale without exposing a public domain, use **Tailscale Serve** for automatic trusted HTTPS certificates on your private MagicDNS hostname:

```bash
# 1. Enable HTTPS certificates in your Tailscale admin console
# 2. Set STATERA_PUBLIC_URL=https://statera.your-tailnet.ts.net and STATERA_TRUST_PROXY=1 in .env
# 3. Publish loopback :8432 exclusively inside your tailnet:
tailscale serve --bg http://127.0.0.1:8432
```
Passkeys, TOTP step-up, and `; Secure` cookies now work cleanly across laptops, tablets, and POS iPads with zero public attack surface.

---

## 4. Optional Local Companion Bridges (Loopback Only)

Statera keeps its core binary free of copyleft or proprietary SDK dependencies by talking to optional local bridges over `127.0.0.1` with mandatory `HMAC-SHA256` (`X-Statera-Signature`):

| Bridge | Script | Default Bind | Env Var on Statera |
|---|---|---|---|
| **AqBanking / Hibiscus (German FinTS / SEPA)** | `deploy/bridges/aqbanking_bridge.py` | `127.0.0.1:18490` | `STATERA_AQBANKING_BRIDGE_URL=http://127.0.0.1:18490` |
| **ELSTER ERiC (Direct Finanzamt Transmission)** | `deploy/bridges/eric_sidecar.py` | `127.0.0.1:18491` | `STATERA_ERIC_SIDECAR_URL=http://127.0.0.1:18491` |

Both bridges refuse to start if `STATERA_WEBHOOK_SECRET` is empty, and `aqbanking_bridge.py` requires explicit `AQBANKING_ALLOW_LIVE_SEPA=1` before executing live SEPA transfers.

---

## 5. PostgreSQL 16+ `SERIALIZABLE` Enterprise Feature (`--features postgres`)

By default, Statera runs on embedded SQLite WAL (`PRAGMA journal_mode=WAL`, single file, zero external DB maintenance), which handles single-organization and multi-venue workloads comfortably.

For organizations compiling Statera with `--features wasm,postgres` (already enabled in the official container image):
- `statera-store` includes the PostgreSQL 16+ `ISOLATION LEVEL SERIALIZABLE` transaction parity layer (`crates/statera-store/src/pg_serializable.rs`) with automatic bounded exponential retry on `SQLSTATE 40001` (`serialization_failure`) and `40P01` (`deadlock_detected`).
- Use PostgreSQL 16+ with `default_transaction_isolation = 'serializable'`, `sslmode=require`, and dedicated role credentials when testing or running the Enterprise PostgreSQL parity backend.

---

## 6. Encrypted Backups & Automated `--verify-restore` DR Drill

Never trust a backup you have not restored. Statera's `backup` command takes a consistent online SQLite snapshot, encrypts it with `age`, and — with `--verify-restore` — immediately decrypts to a temporary file and runs full ledger + audit-chain verification (`verify_all()`).

### Daily Encrypted Backup + Immediate Restore Proof
```bash
# Native binary example (keep identity key on separate host/vault in production!)
statera --db /srv/statera/storage/statera.db backup \
  --out /srv/statera/backups/statera-$(date +%F).age \
  --recipient "$(grep '# public key:' ~/statera-backup.key | awk '{print $4}')" \
  --identity ~/statera-backup.key \
  --verify-restore
```

### Containerized Backup (No Shell Needed in Container)
```bash
docker run --rm --user 1000:1000 \
  -v /srv/statera/storage:/storage:ro \
  -v /srv/statera/backups:/backups \
  ghcr.io/hemangkumawat/statera:0.17.0 \
  --db /storage/statera.db backup \
  --out /backups/statera-$(date +%F).age \
  --recipient "age1replacewithyourpublickey..."
```

### Quarterly Full Restore Drill (On a Separate Staging Host)
```bash
statera restore \
  --input /srv/statera/backups/statera-2026-12-26.age \
  --identity ~/statera-backup.key \
  --out-db /tmp/statera-drill.db

statera --db /tmp/statera-drill.db verify --json
rm -f /tmp/statera-drill.db*
```

**Backup Hygiene Checklist:**
- Keep the decryption key (`~/statera-backup.key`) physically separate from the backup destination (`statera backup` refuses to write `--key-out` into the same directory as `--out`).
- Replicate encrypted `.age` files off-site (e.g. EU Storage Box via `rsync`/`rclone` over SSH) and retain yearly archive snapshots for German `§ 147 AO` (8–10 years).

---

## 7. Safe Upgrades

1. Take an encrypted backup with `--verify-restore` before pulling a new tag.
2. Pull the pinned version tag (`ghcr.io/hemangkumawat/statera:0.17.0` — never `:latest` in production).
3. Restart the container (`docker compose up -d`) — Statera applies monotonic forward schema migrations automatically.
4. Run `statera --db /storage/statera.db doctor` and `verify --json` after restart.
