#!/bin/sh
# Statera Public Demo Sandbox Hourly Reset Script
# Restores the live demo SQLite database from a clean golden snapshot without
# ever mounting docker.sock into any container.
set -eu

SANDBOX_ROOT="${SANDBOX_DATA_DIR:-/var/lib/statera-sandbox}"
GOLDEN_DIR="${SANDBOX_ROOT}/golden"
LIVE_DIR="${SANDBOX_ROOT}/live"
COMPOSE_FILE="${SANDBOX_COMPOSE_FILE:-/opt/statera/deploy/sandbox/docker-compose.yml}"
PROFILE="${STATERA_PROFILE:-hospitality-starter}"
REBUILD_GOLDEN="0"

if [ "${1:-}" = "--rebuild-golden" ]; then
  REBUILD_GOLDEN="1"
fi

mkdir -p "${GOLDEN_DIR}" "${LIVE_DIR}"
chmod 0700 "${GOLDEN_DIR}" "${LIVE_DIR}"
if [ "$(id -u)" -eq 0 ]; then
  chown 1000:1000 "${GOLDEN_DIR}" "${LIVE_DIR}"
fi

build_golden_snapshot() {
  echo "==> Building clean golden demo snapshot in ${GOLDEN_DIR} (profile=${PROFILE})..."
  rm -f "${GOLDEN_DIR}/statera.db" \
        "${GOLDEN_DIR}/statera.db-wal" \
        "${GOLDEN_DIR}/statera.db-shm" \
        "${GOLDEN_DIR}/.statera.mldsa65.key" \
        "${GOLDEN_DIR}/.statera.merkle-anchors.jsonl"

  if [ -x /usr/local/bin/statera ]; then
    /usr/local/bin/statera --db "${GOLDEN_DIR}/statera.db" seed-demo >/dev/null
    /usr/local/bin/statera --db "${GOLDEN_DIR}/statera.db" module profile "${PROFILE}" >/dev/null
  else
    IMAGE="${STATERA_IMAGE:-ghcr.io/hemangkumawat/statera:0.17.0}"
    docker run --rm --user 1000:1000 --read-only --cap-drop ALL \
      --security-opt no-new-privileges:true \
      -v "${GOLDEN_DIR}:/storage" \
      "${IMAGE}" /usr/local/bin/statera --db /storage/statera.db seed-demo >/dev/null
    docker run --rm --user 1000:1000 --read-only --cap-drop ALL \
      --security-opt no-new-privileges:true \
      -v "${GOLDEN_DIR}:/storage" \
      "${IMAGE}" /usr/local/bin/statera --db /storage/statera.db module profile "${PROFILE}" >/dev/null
  fi

  if [ "$(id -u)" -eq 0 ]; then
    chown 1000:1000 "${GOLDEN_DIR}/statera.db"
    [ -f "${GOLDEN_DIR}/.statera.mldsa65.key" ] && chown 1000:1000 "${GOLDEN_DIR}/.statera.mldsa65.key"
    [ -f "${GOLDEN_DIR}/.statera.merkle-anchors.jsonl" ] && chown 1000:1000 "${GOLDEN_DIR}/.statera.merkle-anchors.jsonl"
  fi
}

if [ "${REBUILD_GOLDEN}" = "1" ] || [ ! -f "${GOLDEN_DIR}/statera.db" ]; then
  build_golden_snapshot
fi

echo "==> Stopping sandbox container for clean snapshot swap..."
docker compose -f "${COMPOSE_FILE}" stop statera-sandbox

rm -f "${LIVE_DIR}/statera.db" \
      "${LIVE_DIR}/statera.db-wal" \
      "${LIVE_DIR}/statera.db-shm" \
      "${LIVE_DIR}/.statera.mldsa65.key" \
      "${LIVE_DIR}/.statera.merkle-anchors.jsonl"

cp -p "${GOLDEN_DIR}/statera.db" "${LIVE_DIR}/statera.db.tmp.$$"
mv -f "${LIVE_DIR}/statera.db.tmp.$$" "${LIVE_DIR}/statera.db"

if [ -f "${GOLDEN_DIR}/.statera.mldsa65.key" ]; then
  cp -p "${GOLDEN_DIR}/.statera.mldsa65.key" "${LIVE_DIR}/.statera.mldsa65.key.tmp.$$"
  chmod 0600 "${LIVE_DIR}/.statera.mldsa65.key.tmp.$$"
  mv -f "${LIVE_DIR}/.statera.mldsa65.key.tmp.$$" "${LIVE_DIR}/.statera.mldsa65.key"
fi

if [ -f "${GOLDEN_DIR}/.statera.merkle-anchors.jsonl" ]; then
  cp -p "${GOLDEN_DIR}/.statera.merkle-anchors.jsonl" "${LIVE_DIR}/.statera.merkle-anchors.jsonl.tmp.$$"
  mv -f "${LIVE_DIR}/.statera.merkle-anchors.jsonl.tmp.$$" "${LIVE_DIR}/.statera.merkle-anchors.jsonl"
fi

if [ "$(id -u)" -eq 0 ]; then
  chown 1000:1000 "${LIVE_DIR}/statera.db"
  [ -f "${LIVE_DIR}/.statera.mldsa65.key" ] && chown 1000:1000 "${LIVE_DIR}/.statera.mldsa65.key"
  [ -f "${LIVE_DIR}/.statera.merkle-anchors.jsonl" ] && chown 1000:1000 "${LIVE_DIR}/.statera.merkle-anchors.jsonl"
fi

echo "==> Starting refreshed sandbox container..."
docker compose -f "${COMPOSE_FILE}" up -d statera-sandbox
echo "==> Sandbox reset complete."
