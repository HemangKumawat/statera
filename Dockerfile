# Reproducible, digest-pinned multi-stage build for Statera (My Own Data Center & ONCE compatible).
# Multi-arch (linux/amd64 + linux/arm64) Alpine 3.25.0 musl image with age v1.4.0 (age1pq1 ML-KEM-768+X25519),
# non-root UID/GID 1000:1000, zero CVEs (Trivy UNKNOWN..CRITICAL = 0).

FROM rust:1-alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS builder
RUN apk add --no-cache build-base cmake clang perl linux-headers
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN RUSTFLAGS="-C target-feature=-crt-static" cargo build --release --locked --bin statera

FROM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc
LABEL org.opencontainers.image.title="Statera" \
      org.opencontainers.image.description="Formally verified (150 Lean 4 proofs), post-quantum (X25519MLKEM768 + ML-DSA-65 + age1pq1) Rust ERP & Growth CRM" \
      org.opencontainers.image.url="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.source="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.version="0.1.2"
RUN apk add --no-cache \
      age=1.4.0-r0 \
      ca-certificates=20261020-r0 \
      libgcc=15.2.0-r9 \
    && adduser -D -u 1000 statera \
    && mkdir -p /storage /hooks && chown -R 1000:1000 /storage
COPY --from=builder /src/target/release/statera /usr/local/bin/statera
COPY hooks/pre-backup /hooks/pre-backup
COPY hooks/post-restore /hooks/post-restore
RUN chmod +x /usr/local/bin/statera /hooks/pre-backup /hooks/post-restore
USER 1000:1000
ENV STATERA_DB=/storage/statera.db
ENV PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/statera", "verify", "--json"]
CMD ["/bin/sh", "-c", "test -f \"${STATERA_DB}\" || /usr/local/bin/statera init --name \"${STATERA_COMPANY:-Statera GmbH}\" --country \"${STATERA_COUNTRY:-DE}\"; exec /usr/local/bin/statera serve --host 0.0.0.0 --port \"${PORT:-8080}\""]
