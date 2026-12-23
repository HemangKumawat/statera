//! Strict TLS 1.3 Post-Quantum Hybrid Key Exchange (`X25519MLKEM768` + `SECP256R1MLKEM768`)
//! builders for inbound HTTPS listeners and outbound HTTP/SMTP/IMAP clients, plus the
//! compile-time pinned `ML-DSA-65` cartridge release trust anchor.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::{self as alc, kx_group};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::PqcError;

/// Compile-time pinned canonical `ML-DSA-65` release verification public key (never fetched
/// from the same untrusted remote repo as a downloaded manifest).
pub const PINNED_RELEASE_PUBKEY_HEX: &str =
    include_str!("../../../cartridges/release-pubkey.ml-dsa-65.hex");

/// Key-exchange preference policy for TLS 1.3 connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KxPolicy {
    /// Strictly hybrid post-quantum only (`X25519MLKEM768`, `SECP256R1MLKEM768`).
    /// Rejects classical-only clients/servers.
    HybridOnly,
    /// Offers hybrid post-quantum FIRST (`X25519MLKEM768` -> `SECP256R1MLKEM768`) with
    /// graceful fallback to `X25519` for older third-party servers/browsers.
    HybridPreferred,
}

/// Build an `aws-lc-rs` `CryptoProvider` with `X25519MLKEM768` explicitly FIRST in `kx_groups`.
pub fn build_pqc_crypto_provider(policy: KxPolicy) -> Arc<CryptoProvider> {
    let mut provider = alc::default_provider();
    provider.kx_groups = match policy {
        KxPolicy::HybridOnly => vec![kx_group::X25519MLKEM768, kx_group::SECP256R1MLKEM768],
        KxPolicy::HybridPreferred => vec![
            kx_group::X25519MLKEM768,
            kx_group::SECP256R1MLKEM768,
            kx_group::X25519,
            kx_group::SECP256R1,
        ],
    };
    Arc::new(provider)
}

/// Ensure the process-wide `rustls` default crypto provider puts `X25519MLKEM768` FIRST.
pub fn ensure_aws_lc_crypto_provider() {
    let provider = build_pqc_crypto_provider(KxPolicy::HybridPreferred);
    let _ = Arc::try_unwrap(provider)
        .unwrap_or_else(|arc| (*arc).clone())
        .install_default();
}

/// Build a native TLS 1.3-only `rustls::ServerConfig` with explicit `KxPolicy`.
pub fn build_tls13_pqc_server_config_with_policy(
    cert_pem_path: &Path,
    key_pem_path: &Path,
    policy: KxPolicy,
) -> Result<Arc<rustls::ServerConfig>, PqcError> {
    let provider = build_pqc_crypto_provider(policy);
    if provider.kx_groups.first().map(|kx| kx.name()) != Some(rustls::NamedGroup::X25519MLKEM768) {
        return Err(PqcError::PolicyRejected(
            "hybrid FIPS 203 key exchange is not the primary TLS group".to_owned(),
        ));
    }
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert_pem_path)
        .map_err(|e| PqcError::PolicyRejected(format!("TLS cert PEM read failed: {e}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| PqcError::PolicyRejected(format!("TLS cert PEM parse failed: {e}")))?;
    if certs.is_empty() {
        return Err(PqcError::PolicyRejected(
            "TLS cert PEM contains zero certificates".to_owned(),
        ));
    }
    let key = PrivateKeyDer::from_pem_file(key_pem_path)
        .map_err(|e| PqcError::PolicyRejected(format!("TLS private key PEM load failed: {e}")))?;
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| PqcError::PolicyRejected(format!("TLS 1.3 config rejected: {e}")))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| PqcError::PolicyRejected(format!("TLS cert/key mismatch: {e}")))?;
    Ok(Arc::new(cfg))
}

/// Default TLS 1.3 server config (`X25519MLKEM768` primary, `X25519` fallback unless strict).
pub fn build_tls13_pqc_server_config(
    cert_pem_path: &Path,
    key_pem_path: &Path,
) -> Result<Arc<rustls::ServerConfig>, PqcError> {
    build_tls13_pqc_server_config_with_policy(cert_pem_path, key_pem_path, KxPolicy::HybridPreferred)
}

fn build_root_store() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Ok(extra_ca) = std::env::var("STATERA_EXTRA_CA_FILE")
        && !extra_ca.trim().is_empty()
        && let Ok(iter) = CertificateDer::pem_file_iter(Path::new(extra_ca.trim()))
    {
        for cert in iter.flatten() {
            let _ = roots.add(cert);
        }
    }
    roots
}

/// Build an owned outbound `TLS 1.3` `rustls::ClientConfig` (`X25519MLKEM768` FIRST) ready for
/// `reqwest::ClientBuilder::use_preconfigured_tls(...)` or `tokio-rustls`.
pub fn build_tls13_pqc_client_config_owned(
    policy: KxPolicy,
) -> Result<rustls::ClientConfig, PqcError> {
    ensure_aws_lc_crypto_provider();
    let provider = build_pqc_crypto_provider(policy);
    let roots = build_root_store();
    // Prefer TLS 1.3 (X25519MLKEM768) first, while permitting TLS 1.2 fallback for external German IMAP/SMTP/bank servers.
    rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| PqcError::PolicyRejected(format!("TLS client config rejected: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth()
        .pipe_ok()
}

trait PipeOk: Sized {
    fn pipe_ok(self) -> Result<Self, PqcError> {
        Ok(self)
    }
}
impl PipeOk for rustls::ClientConfig {}

static CACHED_CLIENT_CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();

/// Cached outbound `TLS 1.3` `X25519MLKEM768`-primary `rustls::ClientConfig` (`webpki-roots` + optional `STATERA_EXTRA_CA_FILE`).
pub fn build_tls13_pqc_client_config() -> Result<Arc<rustls::ClientConfig>, PqcError> {
    if let Some(cfg) = CACHED_CLIENT_CFG.get() {
        return Ok(Arc::clone(cfg));
    }
    let built = Arc::new(build_tls13_pqc_client_config_owned(KxPolicy::HybridPreferred)?);
    let _ = CACHED_CLIENT_CFG.set(Arc::clone(&built));
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_kx_group_is_strictly_first() {
        let strict = build_pqc_crypto_provider(KxPolicy::HybridOnly);
        assert_eq!(strict.kx_groups[0].name(), rustls::NamedGroup::X25519MLKEM768);
        assert!(strict.kx_groups.iter().all(|g| g.name() != rustls::NamedGroup::X25519));

        let pref = build_pqc_crypto_provider(KxPolicy::HybridPreferred);
        assert_eq!(pref.kx_groups[0].name(), rustls::NamedGroup::X25519MLKEM768);
        assert!(build_tls13_pqc_client_config_owned(KxPolicy::HybridPreferred).is_ok());
        assert!(PINNED_RELEASE_PUBKEY_HEX.trim().len() >= 100);
    }
}
