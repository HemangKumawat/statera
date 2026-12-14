# Reproducible multi-stage build for Statera (My Own Data Center & ONCE compatible).
# Stage 1: Build embedded React/TypeScript UI (0 Node runtime in final image).
# Stage 2: Build single static Rust binary embedding ui/app/dist via build.rs.
# Stage 3: Hardened non-root Alpine 3.25.0 runtime with age v1.4.0 (age1pq1), zero CVEs.

FROM node:22-alpine@sha256:4e5e4d771c83a7427bf92fa7706b43a3bb0e0374ff2583319a4af2e46e05e694 AS ui-builder
WORKDIR /ui
COPY ui/app/package.json ui/app/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY ui/app ./
RUN npm run build

FROM rust:1-alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS builder
RUN apk add --no-cache build-base cmake clang perl linux-headers
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY cartridges ./cartridges
COPY skills ./skills
COPY .statera ./.statera
COPY --from=ui-builder /ui/dist ./ui/app/dist
RUN TARGET="$(uname -m)-unknown-linux-musl" \
    && CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static" \
       CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static" \
       cargo build --release --locked --target "${TARGET}" -p statera-cli --bin statera --features wasm,postgres \
    && strip "target/${TARGET}/release/statera" \
    && cp "target/${TARGET}/release/statera" /src/statera-static \
    && ! readelf -l /src/statera-static | grep -q INTERP

FROM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc
LABEL org.opencontainers.image.title="Statera" \
      org.opencontainers.image.description="Formally verified (357 Lean 4 theorems / 46 modules, 6 Lanyon specs), post-quantum (X25519MLKEM768 + ML-DSA-65 + ML-KEM-1024 + age1pq1), AI-native Rust ERP, POS, Delivery, Science Lab & Growth CRM" \
      org.opencontainers.image.url="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.source="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.version="0.8.2"
RUN apk add --no-cache \
      age=1.4.0-r0 \
      ca-certificates=20261020-r0 \
    && adduser -D -u 1000 statera \
    && mkdir -p /storage /hooks && chown -R 1000:1000 /storage
COPY --from=builder /src/statera-static /usr/local/bin/statera
COPY cartridges/workflows /usr/local/share/statera/workflows
COPY hooks/pre-backup /hooks/pre-backup
COPY hooks/post-restore /hooks/post-restore
RUN chmod +x /usr/local/bin/statera /hooks/pre-backup /hooks/post-restore
USER 1000:1000
ENV STATERA_DB=/storage/statera.db
ENV STATERA_FISCAL_MODE=de_prod
ENV PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/bin/sh", "-c", "wget -qO- \"http://127.0.0.1:${PORT:-8080}/up\""]
CMD ["/bin/sh", "-eu", "-c", "if [ ! -f \"${STATERA_DB}\" ]; then /usr/local/bin/statera init --name \"${STATERA_COMPANY:-Statera GmbH}\" --country \"${STATERA_COUNTRY:-DE}\"; /usr/local/bin/statera auth invite --email \"${STATERA_OWNER_EMAIL:-owner@statera.local}\" --name \"Owner\" --role owner; fi; exec /usr/local/bin/statera serve --host 0.0.0.0 --port \"${PORT:-8080}\""]
