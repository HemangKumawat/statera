# Reproducible multi-stage build for Statera (My Own Data Center & ONCE compatible).
# Stage 1: Build embedded React/TypeScript UI (0 Node runtime in final image).
# Stage 2: Build single static Rust binary embedding ui/app/dist via build.rs.
# Stage 3: Build 100% static Go 1.27.5 age v1.4.0 + age-keygen (x/crypto v0.62.0, 0 CVEs).
# Stage 4: Assemble minimal zero-OS rootfs (CA bundle + non-root /storage + multicall /hooks, zero musl/busybox/shell).
# Stage 5: Distroless FROM scratch runtime (0 OS packages, 0 dynamic libs, 0 CVEs across amd64 & arm64).

FROM node:22-alpine@sha256:4e5e4d771c83a7427bf92fa7706b43a3bb0e0374ff2583319a4af2e46e05e694 AS ui-builder
WORKDIR /ui
COPY ui/app/package.json ui/app/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY ui/app ./
RUN npm run build

FROM rust:1-alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS builder
ARG STATERA_VERSION=0.17.0
ENV STATERA_VERSION=${STATERA_VERSION}
ARG STATERA_RELEASE_REPO=HemangKumawat/statera
ENV STATERA_RELEASE_REPO=${STATERA_RELEASE_REPO}
RUN apk add --no-cache build-base cmake clang perl linux-headers
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY cartridges ./cartridges
COPY rules ./rules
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

FROM golang:1.27-alpine@sha256:5f45016684b61f62471a0fb44e9f5db16a4583df2cd2897c8e601123415c124d AS age-builder
RUN apk add --no-cache git \
    && git clone --depth 1 --branch v1.4.0 https://github.com/FiloSottile/age.git /age \
    && cd /age \
    && test "$(git rev-parse HEAD)" = "27282b6f4feedd127d810e21e119d1ca61fcbadb" \
    && go get golang.org/x/crypto@v0.62.0 \
    && go mod tidy \
    && CGO_ENABLED=0 go build -trimpath -ldflags="-s -w -X main.Version=v1.4.0" -o /out/age ./cmd/age \
    && CGO_ENABLED=0 go build -trimpath -ldflags="-s -w -X main.Version=v1.4.0" -o /out/age-keygen ./cmd/age-keygen \
    && chmod 0755 /out/age /out/age-keygen

FROM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc AS runtime-deps
RUN apk add --no-cache ca-certificates=20261020-r0 \
    && mkdir -p /rootfs/storage /rootfs/tmp /rootfs/etc/ssl/certs /rootfs/usr/bin /rootfs/usr/local/bin /rootfs/usr/local/share/statera /rootfs/hooks \
    && chmod 1777 /rootfs/tmp \
    && chown 1000:1000 /rootfs/storage \
    && printf 'root:x:0:0:root:/root:/sbin/nologin\nstatera:x:1000:1000:statera:/storage:/sbin/nologin\n' > /rootfs/etc/passwd \
    && printf 'root:x:0:\nstatera:x:1000:\n' > /rootfs/etc/group \
    && cp /etc/ssl/certs/ca-certificates.crt /rootfs/etc/ssl/certs/ca-certificates.crt \
    && ln -s /usr/local/bin/statera /rootfs/hooks/pre-backup \
    && ln -s /usr/local/bin/statera /rootfs/hooks/post-restore

FROM scratch
ARG STATERA_VERSION=0.17.0
LABEL org.opencontainers.image.title="Statera" \
      org.opencontainers.image.description="Local-first, modular, AI-native Rust OS for organizations — accounting, POS, CRM, documents, and encrypted backups in one static binary" \
      org.opencontainers.image.url="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.source="https://github.com/HemangKumawat/statera" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.version="${STATERA_VERSION}"
COPY --from=runtime-deps /rootfs /
COPY --from=age-builder /out/age /usr/bin/age
COPY --from=age-builder /out/age-keygen /usr/bin/age-keygen
COPY --from=builder /src/statera-static /usr/local/bin/statera
COPY cartridges/workflows /usr/local/share/statera/workflows
USER 1000:1000
ENV PATH="/usr/local/bin:/usr/bin"
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
ENV STATERA_DB=/storage/statera.db
ENV STATERA_PROFILE=minimal-books
ENV STATERA_FISCAL_MODE=de_prod
ENV PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/statera", "container", "healthcheck"]
CMD ["/usr/local/bin/statera", "container", "boot"]
