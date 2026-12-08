# Security Policy

## Cryptographic & Verification Guarantees
- **Memory safety:** Workspace enforces `#![forbid(unsafe_code)]` with pedantic Clippy `-D warnings`.
- **Formal invariants:** 150 kernel-checked Lean 4 theorems across 19 modules (`proof/*.lean`, `0 sorryAx`), differentially tested against the compiled Rust binary (`proof/Oracle.lean`).
- **Post-quantum baseline (`IWinter`):** Hybrid TLS 1.3 (`X25519MLKEM768` via `rustls` + `aws-lc-rs`), NIST FIPS 204 `ML-DSA-65` signed `SHA3-256` append-only audit chains & conversion envelopes, and `age1pq1` (`ML-KEM-768 + X25519`, `age v1.4.0`) encrypted database backups.
- **Container posture:** Non-root UID/GID `1000:1000`, digest-pinned Alpine 3.25.0 base, zero outbound network connections by default, and automated Trivy `UNKNOWN..CRITICAL` zero-CVE gating on both `Cargo.lock` and the published container image.

## Reporting a Vulnerability
Please report security issues privately via GitHub Security Advisories at
https://github.com/HemangKumawat/statera/security/advisories/new rather than opening a public issue.
