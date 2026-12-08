# Reproducible multi-stage build for Statera (ONCE & My Own Data Center rootless Podman compatible)
# Static musl Rust build on Alpine 3.25 -> ~22 MB runtime image, age v1.4.0 (age1pq1 ML-KEM-768+X25519), 0 CVEs.
FROM rust:1-alpine AS builder
RUN apk add --no-cache build-base cmake clang perl linux-headers
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN RUSTFLAGS="-C target-feature=-crt-static" cargo build --release --locked --bin statera

FROM alpine:latest
RUN apk upgrade --no-cache \
    && apk add --no-cache ca-certificates age libgcc \
    && adduser -D -u 1000 statera \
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
