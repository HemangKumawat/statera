# Security Policy

## Cryptographic & Verification Guarantees
- **Memory safety:** Workspace enforces `#![forbid(unsafe_code)]` with pedantic Clippy `-D warnings`.
- **Formal invariants:** 527 kernel-checked formal theorems across 55 proof modules (`proof/`), differentially tested against the compiled Rust binary (594 live vectors).
- **Cryptographic baseline:** Hybrid TLS 1.3 (NIST FIPS 203 + X25519 via `rustls` + `aws-lc-rs`), NIST FIPS 204 digital signatures over `SHA3-256` append-only audit chains & conversion envelopes, and `age v1.4.0` hybrid encrypted database backups.
- **Container posture:** Non-root UID/GID `1000:1000`, `FROM scratch` distroless final image (CA bundle built from digest-pinned Alpine 3.25.0), zero outbound network connections by default, and automated Trivy `UNKNOWN..CRITICAL` zero-CVE gating on both `Cargo.lock` and the published container image.

## Reporting a Vulnerability
Please report security issues privately via this repository's GitHub Security Advisories (`Security -> Advisories -> New draft security advisory`) rather than opening a public issue.
