# ONCE-compatible Statera container (`basecamp/once` contract: port 80, /up, /storage, /hooks/*)
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates age && rm -rf /var/lib/apt/lists/*
COPY dist/statera /usr/local/bin/statera
COPY hooks/pre-backup /hooks/pre-backup
COPY hooks/post-restore /hooks/post-restore
RUN chmod +x /usr/local/bin/statera /hooks/pre-backup /hooks/post-restore && mkdir -p /storage
ENV STATERA_DB=/storage/statera.db
ENV PORT=80
EXPOSE 80
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/statera", "verify", "--json"]
CMD ["/bin/sh", "-c", "test -f /storage/statera.db || /usr/local/bin/statera init --name \"${STATERA_COMPANY:-Statera GmbH}\" --country DE; exec /usr/local/bin/statera serve --host 0.0.0.0 --port ${PORT:-80}"]
