# Reproducible multi-stage build for Statera (ONCE & My Own Data Center rootless Podman compatible)
FROM rust:1.88-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang perl && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked --bin statera

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates age && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 1000 statera \
    && mkdir -p /storage /hooks && chown -R statera:statera /storage
COPY --from=builder /src/target/release/statera /usr/local/bin/statera
COPY hooks/pre-backup /hooks/pre-backup
COPY hooks/post-restore /hooks/post-restore
RUN chmod +x /usr/local/bin/statera /hooks/pre-backup /hooks/post-restore
USER statera
ENV STATERA_DB=/storage/statera.db
ENV PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/statera", "verify", "--json"]
CMD ["/bin/sh", "-c", "test -f \"${STATERA_DB}\" || /usr/local/bin/statera init --name \"${STATERA_COMPANY:-Statera GmbH}\" --country \"${STATERA_COUNTRY:-DE}\"; exec /usr/local/bin/statera serve --host 0.0.0.0 --port \"${PORT:-8080}\""]
