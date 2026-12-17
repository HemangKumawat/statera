# Reproducible multi-stage build for Statera (My Own Data Center & ONCE compatible).
# Stage 1: Build embedded React/TypeScript UI (0 Node runtime in final image).
# Stage 2: Build single static Rust binary embedding ui/app/dist via build.rs.
# Stage 3: Assemble minimal zero-OS rootfs (age1pq1 + CA bundle + musl loader, zero busybox/shell).
# Stage 4: Distroless FROM scratch runtime (0 Alpine packages, 0 busybox CVEs across amd64 & arm64).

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
    && chmod 0755 /src/statera-static \
    && ! readelf -l /src/statera-static | grep -q INTERP

FROM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc AS runtime-deps
RUN apk add --no-cache \
      age=1.4.0-r0 \
      ca-certificates=20261020-r0 \
    && mkdir -p /rootfs/storage /rootfs/tmp /rootfs/etc/ssl/certs /rootfs/usr/bin /rootfs/usr/local/bin /rootfs/usr/local/share/statera /rootfs/hooks /rootfs/lib \
    && chmod 1777 /rootfs/tmp \
    && chown 1000:1000 /rootfs/storage \
    && printf 'root:x:0:0:root:/root:/sbin/nologin\nstatera:x:1000:1000:statera:/storage:/sbin/nologin\n' > /rootfs/etc/passwd \
    && printf 'root:x:0:\nstatera:x:1000:\n' > /rootfs/etc/group \
    && cp -a /lib/ld-musl-*.so.1 /lib/libc.musl-*.so.1 /rootfs/lib/ \
    && cp -a /usr/bin/age /usr/bin/age-keygen /rootfs/usr/bin/ \
    && cp /etc/ssl/certs/ca-certificates.crt /rootfs/etc/ssl/certs/ca-certificates.crt \
    && ln -s /usr/local/bin/statera /rootfs/hooks/pre-backup \
    && ln -s /usr/local/bin/statera /rootfs/hooks/post-restore

FROM scratch
LABEL org.opencontainers.image.title="Statera" \
      org.opencontainers.image.description="Formally verified (369 Lean 4 theorems / 47 modules, 6 Lanyon specs), post-quantum (X25519MLKEM768 + ML-DSA-65 + ML-KEM-1024 + age1pq1), AI-native Rust ERP, POS, Delivery, Science Lab & Growth CRM" \
      org.opencontainers.image.url="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.source="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.version="0.8.3"
COPY --from=runtime-deps /rootfs /
COPY --from=builder /src/statera-static /usr/local/bin/statera
COPY cartridges/workflows /usr/local/share/statera/workflows
USER 1000:1000
ENV PATH="/usr/local/bin:/usr/bin"
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
ENV STATERA_DB=/storage/statera.db
ENV STATERA_FISCAL_MODE=de_prod
ENV PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/statera", "container", "healthcheck"]
CMD ["/usr/local/bin/statera", "container", "boot"]
