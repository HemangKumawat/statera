//! Cryptographic runtime primitives: CSPRNG tokens, `Argon2id` password hashing,
//! RFC 6238 TOTP, real `WebAuthn`/FIDO2 assertion verification (`ES256`/`EdDSA`),
//! external `0600` `ML-DSA-65` keyfile persistence, external Merkle-root anchoring,
//! and TLS 1.3-only `X25519MLKEM768` `rustls::ServerConfig` construction.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use statera_core::banking::check_passkey_sign_count;

use crate::{AuditKeypair, PqcError, sha256_hex};

/// Generate `byte_len` cryptographically random bytes encoded as lowercase hex.
pub fn random_token_hex(byte_len: usize) -> Result<String, PqcError> {
    let mut buf = vec![0_u8; byte_len];
    aws_lc_rs::rand::fill(&mut buf).map_err(|_| PqcError::Keygen("CSPRNG failed".to_owned()))?;
    Ok(hex::encode(buf))
}

/// Generate `byte_len` cryptographically random bytes encoded as unpadded base64url.
pub fn random_token_b64url(byte_len: usize) -> Result<String, PqcError> {
    let mut buf = vec![0_u8; byte_len];
    aws_lc_rs::rand::fill(&mut buf).map_err(|_| PqcError::Keygen("CSPRNG failed".to_owned()))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

/// Hash a password with `Argon2id` (PHC string format).
pub fn hash_password_argon2(password: &str) -> Result<String, PqcError> {
    let mut salt_bytes = [0_u8; 16];
    aws_lc_rs::rand::fill(&mut salt_bytes)
        .map_err(|_| PqcError::Keygen("CSPRNG salt failed".to_owned()))?;
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|e| PqcError::Keygen(format!("argon2 salt error: {e}")))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| PqcError::Keygen(format!("argon2 hash failed: {e}")))
}

/// Verify a plaintext password against a stored `Argon2id` PHC string.
pub fn verify_password_argon2(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Verify an RFC 6238 6-digit HMAC-SHA1 TOTP code within `±skew_steps` (30s steps).
pub fn verify_totp_sha1(secret_bytes: &[u8], code: &str, unix_secs: u64, skew_steps: u64) -> bool {
    let clean = code.trim();
    if clean.len() != 6 || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let step = unix_secs / 30;
    let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret_bytes);
    let min_step = step.saturating_sub(skew_steps);
    let max_step = step.saturating_add(skew_steps);
    for counter in min_step..=max_step {
        let tag = aws_lc_rs::hmac::sign(&key, &counter.to_be_bytes());
        let bytes = tag.as_ref();
        let offset = usize::from(bytes[bytes.len() - 1] & 0x0f);
        let bin = (u32::from(bytes[offset] & 0x7f) << 24)
            | (u32::from(bytes[offset + 1]) << 16)
            | (u32::from(bytes[offset + 2]) << 8)
            | u32::from(bytes[offset + 3]);
        let expected = format!("{:06}", bin % 1_000_000);
        if constant_time_eq(expected.as_bytes(), clean.as_bytes()) {
            return true;
        }
    }
    false
}

/// Constant-time byte slice equality check.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebAuthnAlg {
    Es256,
    EdDsa,
}

#[derive(Debug, Clone)]
pub struct WebAuthnAssertionInput<'a> {
    pub expected_challenge_b64url: &'a str,
    pub expected_origin: &'a str,
    pub expected_rp_id: &'a str,
    pub stored_sign_count: u64,
    pub public_key_bytes: &'a [u8],
    pub alg: WebAuthnAlg,
    pub authenticator_data: &'a [u8],
    pub client_data_json: &'a [u8],
    pub signature: &'a [u8],
    pub require_user_verified: bool,
}

#[derive(Debug, Deserialize)]
struct ClientDataPayload {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
}

/// Verify a real `WebAuthn` / FIDO2 assertion (challenge, origin, RP ID hash, UP/UV flags,
/// strictly monotonic `sign_count` per `BankingAndSecurity.lean`, and cryptographic
/// `ES256` or `EdDSA` signature over `authenticatorData || SHA-256(clientDataJSON)`).
/// Returns the verified new `sign_count` on success.
pub fn verify_webauthn_assertion(inp: &WebAuthnAssertionInput<'_>) -> Result<u64, PqcError> {
    if inp.authenticator_data.len() < 37 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn authenticatorData too short (< 37 bytes)".to_owned(),
        ));
    }
    let cd: ClientDataPayload = serde_json::from_slice(inp.client_data_json)
        .map_err(|e| PqcError::PolicyRejected(format!("invalid WebAuthn clientDataJSON: {e}")))?;
    if cd.kind != "webauthn.get" {
        return Err(PqcError::PolicyRejected("invalid WebAuthn type".to_owned()));
    }
    if !constant_time_eq(cd.challenge.as_bytes(), inp.expected_challenge_b64url.as_bytes()) {
        return Err(PqcError::PolicyRejected(
            "WebAuthn challenge mismatch".to_owned(),
        ));
    }
    if cd.origin != inp.expected_origin {
        return Err(PqcError::PolicyRejected(
            "WebAuthn origin mismatch".to_owned(),
        ));
    }

    let expected_rp_hash = aws_lc_rs::digest::digest(
        &aws_lc_rs::digest::SHA256,
        inp.expected_rp_id.as_bytes(),
    );
    if !constant_time_eq(&inp.authenticator_data[..32], expected_rp_hash.as_ref()) {
        return Err(PqcError::PolicyRejected(
            "WebAuthn rpIdHash mismatch".to_owned(),
        ));
    }
    let flags = inp.authenticator_data[32];
    if (flags & 0x01) == 0 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn User Present (UP) flag not set".to_owned(),
        ));
    }
    if inp.require_user_verified && (flags & 0x04) == 0 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn User Verified (UV) flag required for step-up".to_owned(),
        ));
    }
    let new_sign_count = u64::from(u32::from_be_bytes([
        inp.authenticator_data[33],
        inp.authenticator_data[34],
        inp.authenticator_data[35],
        inp.authenticator_data[36],
    ]));
    if !check_passkey_sign_count(inp.stored_sign_count, new_sign_count) {
        return Err(PqcError::PolicyRejected(format!(
            "WebAuthn signCount replay detected (stored={}, got={new_sign_count})",
            inp.stored_sign_count
        )));
    }

    let cd_hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, inp.client_data_json);
    let mut signed_msg = Vec::with_capacity(inp.authenticator_data.len() + 32);
    signed_msg.extend_from_slice(inp.authenticator_data);
    signed_msg.extend_from_slice(cd_hash.as_ref());

    let verify_alg: &'static dyn aws_lc_rs::signature::VerificationAlgorithm = match inp.alg {
        WebAuthnAlg::Es256 => &aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1,
        WebAuthnAlg::EdDsa => &aws_lc_rs::signature::ED25519,
    };
    let pub_key = aws_lc_rs::signature::UnparsedPublicKey::new(verify_alg, inp.public_key_bytes);
    pub_key
        .verify(&signed_msg, inp.signature)
        .map_err(|_| PqcError::PolicyRejected("WebAuthn cryptographic signature invalid".to_owned()))?;
    Ok(new_sign_count)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ExternalKeyfilePayload {
    key_id: String,
    alg: String,
    public_key_hex: String,
    secret_key_hex: String,
}

/// Persist an `ML-DSA-65` signing keypair OUTSIDE `statera.db` with strict `0600` mode.
pub fn save_audit_keypair_0600(
    path: &Path,
    key_id: &str,
    kp: &AuditKeypair,
) -> Result<(), PqcError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let payload = ExternalKeyfilePayload {
        key_id: key_id.to_owned(),
        alg: "ML-DSA-65".to_owned(),
        public_key_hex: kp.public_key_hex.clone(),
        secret_key_hex: kp.secret_key_hex.clone(),
    };
    let json_bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| PqcError::Keygen(format!("serialize keyfile failed: {e}")))?;

    let tmp_path = path.with_extension("key.tmp");
    let mut file = open_0600_write(&tmp_path)?;
    file.write_all(&json_bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp_path, path)?;
    enforce_0600(path)?;
    Ok(())
}

#[cfg(unix)]
fn open_0600_write(path: &Path) -> Result<fs::File, std::io::Error> {
    use std::os::unix::fs::OpenOptionsExt as _;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_0600_write(path: &Path) -> Result<fs::File, std::io::Error> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

#[cfg(unix)]
fn enforce_0600(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn enforce_0600(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

/// Load an `ML-DSA-65` signing keypair from an external `0600` keyfile.
pub fn load_audit_keypair_file(path: &Path) -> Result<(String, AuditKeypair), PqcError> {
    let raw = fs::read(path)?;
    let parsed: ExternalKeyfilePayload = serde_json::from_slice(&raw)
        .map_err(|e| PqcError::Keygen(format!("parse keyfile failed: {e}")))?;
    Ok((
        parsed.key_id,
        AuditKeypair {
            public_key_hex: parsed.public_key_hex,
            secret_key_hex: parsed.secret_key_hex,
        },
    ))
}

/// Append a tamper-evident external Merkle-root checkpoint line outside `statera.db`.
pub fn append_external_merkle_anchor(
    anchor_path: &Path,
    seq: u64,
    entry_hash_hex: &str,
    public_key_hex: &str,
    timestamp_rfc3339: &str,
) -> Result<(), PqcError> {
    if let Some(parent) = anchor_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let pk_fp = sha256_hex(public_key_hex.as_bytes());
    let line = format!(
        "{{\"seq\":{seq},\"entry_hash_hex\":\"{entry_hash_hex}\",\"key_sha256\":\"{pk_fp}\",\"anchored_at\":\"{timestamp_rfc3339}\"}}\n"
    );
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(anchor_path)?;
    f.write_all(line.as_bytes())?;
    Ok(())
}

/// Probe whether the local `age-keygen` binary genuinely supports `-pq` (`age1pq1`).
pub fn probe_age_pq_available() -> bool {
    let Ok(out) = Command::new("age-keygen").arg("-h").output() else {
        return false;
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    text.contains("-pq")
}

/// Build a native TLS 1.3-only `rustls::ServerConfig` backed by `aws-lc-rs` with
/// hybrid post-quantum `X25519MLKEM768` enabled and TLS 1.2 disabled at compile time.
pub fn build_tls13_pqc_server_config(
    cert_pem_path: &Path,
    key_pem_path: &Path,
) -> Result<Arc<rustls::ServerConfig>, PqcError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    if !provider
        .kx_groups
        .iter()
        .any(|kx| kx.name() == rustls::NamedGroup::X25519MLKEM768)
    {
        return Err(PqcError::PolicyRejected(
            "rustls aws-lc-rs provider missing X25519MLKEM768".to_owned(),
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

/// Ensure the process-wide `rustls` default crypto provider is `aws-lc-rs` (`X25519MLKEM768`).
pub fn ensure_aws_lc_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// Build an outbound `TLS 1.3` `X25519MLKEM768` `rustls::ClientConfig` backed by `webpki-roots`.
pub fn build_tls13_pqc_client_config() -> Result<Arc<rustls::ClientConfig>, PqcError> {
    ensure_aws_lc_crypto_provider();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| PqcError::PolicyRejected(format!("TLS 1.3 client config rejected: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;

    #[test]
    fn argon2_and_totp_roundtrip() {
        let phc = hash_password_argon2("Statera!Secure2026").expect("argon2 hash");
        assert!(verify_password_argon2("Statera!Secure2026", &phc));
        assert!(!verify_password_argon2("wrong-pass", &phc));

        // RFC 6238 SHA1 test vector: secret "12345678901234567890", T=59 -> 287082
        let secret = b"12345678901234567890";
        assert!(verify_totp_sha1(secret, "287082", 59, 0));
        assert!(!verify_totp_sha1(secret, "000000", 59, 0));
    }

    #[test]
    fn webauthn_ed25519_assertion_enforces_monotonic_sign_count() {
        let kp = Ed25519KeyPair::generate().expect("ed25519 keygen");
        let challenge = random_token_b64url(24).expect("challenge");
        let origin = "https://statera.example.com";
        let rp_id = "statera.example.com";
        let client_data = format!(
            "{{\"type\":\"webauthn.get\",\"challenge\":\"{challenge}\",\"origin\":\"{origin}\"}}"
        );
        let rp_hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, rp_id.as_bytes());
        let mut auth_data = Vec::with_capacity(37);
        auth_data.extend_from_slice(rp_hash.as_ref());
        auth_data.push(0x05); // UP | UV
        auth_data.extend_from_slice(&5_u32.to_be_bytes());

        let cd_hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, client_data.as_bytes());
        let mut msg = auth_data.clone();
        msg.extend_from_slice(cd_hash.as_ref());
        let sig = kp.sign(&msg);

        let inp = WebAuthnAssertionInput {
            expected_challenge_b64url: &challenge,
            expected_origin: origin,
            expected_rp_id: rp_id,
            stored_sign_count: 4,
            public_key_bytes: kp.public_key().as_ref(),
            alg: WebAuthnAlg::EdDsa,
            authenticator_data: &auth_data,
            client_data_json: client_data.as_bytes(),
            signature: sig.as_ref(),
            require_user_verified: true,
        };
        assert_eq!(verify_webauthn_assertion(&inp).expect("valid assertion"), 5);

        // Replaying same sign_count (5 <= 5) MUST fail!
        let mut replay = inp.clone();
        replay.stored_sign_count = 5;
        assert!(verify_webauthn_assertion(&replay).is_err());

        // Origin mismatch MUST fail!
        let mut bad_origin = inp;
        bad_origin.expected_origin = "https://evil.example.com";
        assert!(verify_webauthn_assertion(&bad_origin).is_err());
    }
}
