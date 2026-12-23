//! `statera-pqc` — Real Hardened Post-Quantum Cryptography & Tamper-Evident Audit Chain.
//!
//! - **TLS 1.3 Transport:** `rustls` + `aws-lc-rs` with `X25519MLKEM768` + `SECP256R1MLKEM768` FIRST.
//! - **Audit & Document Signing:** Real NIST FIPS 204 `ML-DSA-65` (`fips204`, `#![forbid(unsafe_code)]`)
//!   with explicit domain separation (`SigDomain`) chained over `SHA3-256` hashes.
//! - **Encrypted Vaults & Backups:** Native hybrid **`ML-KEM-1024 + X25519 + AES-256-GCM`** (`STPQ1`)
//!   plus `age1pq1` interop (classical `age1...` rejected).

mod age_interop;
mod crypto_ops;
pub mod seal;
pub mod secret_io;
pub mod tls;
mod webauthn_reg;

pub use age_interop::{
    LivePqcProbe, decrypt_backup_pq, encrypt_backup_pq, evaluate_live_pqc_profile,
    evaluate_live_pqc_profile_for_alg, generate_age_pq_key, is_valid_age1pq1_recipient,
    probe_live_pqc, rustls_supports_x25519_mlkem768,
};
pub use crypto_ops::{
    WebAuthnAlg, WebAuthnAssertionInput, append_external_merkle_anchor, compute_totp_sha1,
    constant_time_eq, hash_password_argon2, load_audit_keypair_file, probe_age_pq_available,
    random_token_b64url, random_token_hex, save_audit_keypair_0600, verify_password_argon2,
    verify_totp_sha1, verify_totp_sha1_step, verify_webauthn_assertion,
};
pub use webauthn_reg::{
    WebAuthnLoginAssertionInput, WebAuthnRegistrationInput, build_attested_auth_data_for_test,
    parse_webauthn_public_key, verify_webauthn_login_assertion, verify_webauthn_registration_spki,
};
pub use seal::{
    PqSealKeypair, PqSealPublicKey, generate_pq_seal_keypair, load_or_create_pq_seal_keypair_0600,
    load_pq_seal_keypair_readonly, open_bytes_pq, open_stream_pq, seal_bytes_pq, seal_stream_pq,
};
pub use secret_io::{SecretString, read_file_nofollow_0600, write_0600_atomic};
pub use zeroize::Zeroizing;
pub use tls::{
    KxPolicy, PINNED_RELEASE_PUBKEY_HEX, build_pqc_crypto_provider, build_tls13_pqc_client_config,
    build_tls13_pqc_client_config_owned, build_tls13_pqc_server_config,
    build_tls13_pqc_server_config_with_policy, ensure_aws_lc_crypto_provider,
};

use fips204::ml_dsa_65::{self, PK_LEN, SIG_LEN, SK_LEN};
use fips204::traits::{SerDes, Signer, Verifier};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};
use statera_core::security::SigAlg;
use thiserror::Error;
use zeroize::Zeroize;

const AUDIT_CONTEXT: &[u8] = b"statera-gobd-audit-v1";

/// Explicit domain separation for `ML-DSA-65` detached signatures so signed exports, webhooks,
/// backups, or cartridges can NEVER cross-verify as `GoBD` audit-chain signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigDomain {
    AuditChain,
    Cartridge,
    PonsPack,
    Backup,
    Export,
    Webhook,
    OtaRelease,
    StatutoryRulepack,
    WasmPlugin,
}

impl SigDomain {
    pub const fn context_bytes(self) -> &'static [u8] {
        match self {
            Self::AuditChain => AUDIT_CONTEXT,
            Self::Cartridge => b"statera/cartridge/v1",
            Self::PonsPack => b"statera/pons-pack/v1",
            Self::Backup => b"statera/backup/v1",
            Self::Export => b"statera/export/v1",
            Self::Webhook => b"statera/webhook/v1",
            Self::OtaRelease => b"statera/ota-release/v1",
            Self::StatutoryRulepack => b"statera/statutory-rulepack/v1",
            Self::WasmPlugin => b"statera/wasm-plugin/v1",
        }
    }
}

#[derive(Debug, Error)]
pub enum PqcError {
    #[error("signing keygen failed: {0}")]
    Keygen(String),
    #[error("cryptographic signing failed: {0}")]
    Sign(String),
    #[error("invalid key or signature length")]
    InvalidLength,
    #[error("hex decode error: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("cryptographic policy violation: {0}")]
    PolicyRejected(String),
    #[error("encrypted backup command failed: {0}")]
    BackupFailed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AuditKeypair {
    pub public_key_hex: String,
    pub secret_key_hex: String,
}

impl Drop for AuditKeypair {
    fn drop(&mut self) {
        self.secret_key_hex.zeroize();
    }
}

impl std::fmt::Debug for AuditKeypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditKeypair")
            .field("public_key_prefix", &self.public_key_hex.get(..16))
            .field("secret_key_hex", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedAuditEntry {
    pub seq: u64,
    pub prev_hash_hex: String,
    pub payload_hash_hex: String,
    pub entry_hash_hex: String,
    pub sig_alg: SigAlg,
    pub signature_hex: String,
}

pub fn sha3_256_hex(data: &[u8]) -> String {
    let mut hasher = Sha3_256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// `SHA-256` hex digest via `aws-lc-rs` (required by Meta CAPI & Google Ads wire specs).
pub fn sha256_hex(data: &[u8]) -> String {
    let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, data);
    hex::encode(d.as_ref())
}

/// Normalize email (`trim` + ASCII lowercase) and return lowercase `SHA-256` hex (empty string if blank).
pub fn hash_pii_email_sha256(email: &str) -> String {
    let norm = email.trim().to_ascii_lowercase();
    if norm.is_empty() {
        String::new()
    } else {
        sha256_hex(norm.as_bytes())
    }
}

/// Normalize phone number to E.164 digits (`+` + ASCII digits) and return lowercase `SHA-256` hex.
pub fn hash_pii_phone_e164_sha256(phone: &str) -> String {
    let mut norm = String::with_capacity(phone.len());
    for (idx, ch) in phone.trim().chars().enumerate() {
        if ch.is_ascii_digit() || (idx == 0 && ch == '+') {
            norm.push(ch);
        }
    }
    if norm.is_empty() || norm == "+" {
        String::new()
    } else {
        sha256_hex(norm.as_bytes())
    }
}

pub fn generate_ml_dsa_65_keypair() -> Result<AuditKeypair, PqcError> {
    let (pk, sk) = ml_dsa_65::try_keygen().map_err(|e| PqcError::Keygen(e.to_string()))?;
    Ok(AuditKeypair {
        public_key_hex: hex::encode(pk.into_bytes()),
        secret_key_hex: hex::encode(sk.into_bytes()),
    })
}

pub fn compute_entry_hash(seq: u64, prev_hash_hex: &str, payload_hash_hex: &str) -> String {
    let preimage = format!("v1|{seq}|{prev_hash_hex}|{payload_hash_hex}");
    sha3_256_hex(preimage.as_bytes())
}

pub fn sign_audit_entry(
    keypair: &AuditKeypair,
    seq: u64,
    prev_hash_hex: &str,
    payload: &[u8],
) -> Result<SignedAuditEntry, PqcError> {
    let sk_bytes = Zeroizing::new(hex::decode(&keypair.secret_key_hex)?);
    let mut sk_arr: [u8; SK_LEN] = sk_bytes
        .as_slice()
        .try_into()
        .map_err(|_| PqcError::InvalidLength)?;
    let sk = ml_dsa_65::PrivateKey::try_from_bytes(sk_arr)
        .map_err(|e| PqcError::Sign(e.to_string()))?;
    sk_arr.zeroize();

    let payload_hash_hex = sha3_256_hex(payload);
    let entry_hash_hex = compute_entry_hash(seq, prev_hash_hex, &payload_hash_hex);
    let sig = sk
        .try_sign(entry_hash_hex.as_bytes(), AUDIT_CONTEXT)
        .map_err(|e| PqcError::Sign(e.to_string()))?;

    Ok(SignedAuditEntry {
        seq,
        prev_hash_hex: prev_hash_hex.to_owned(),
        payload_hash_hex,
        entry_hash_hex,
        sig_alg: SigAlg::MlDsa65,
        signature_hex: hex::encode(sig),
    })
}

pub fn verify_audit_entry(public_key_hex: &str, entry: &SignedAuditEntry) -> Result<bool, PqcError> {
    if entry.sig_alg != SigAlg::MlDsa65 {
        return Ok(false);
    }
    let expected_hash = compute_entry_hash(entry.seq, &entry.prev_hash_hex, &entry.payload_hash_hex);
    if expected_hash != entry.entry_hash_hex {
        return Ok(false);
    }
    let pk_bytes = hex::decode(public_key_hex)?;
    let pk_arr: [u8; PK_LEN] = pk_bytes.try_into().map_err(|_| PqcError::InvalidLength)?;
    let pk = ml_dsa_65::PublicKey::try_from_bytes(pk_arr)
        .map_err(|_| PqcError::InvalidLength)?;

    let sig_bytes = hex::decode(&entry.signature_hex)?;
    let sig_arr: [u8; SIG_LEN] = sig_bytes.try_into().map_err(|_| PqcError::InvalidLength)?;
    Ok(pk.verify(entry.entry_hash_hex.as_bytes(), &sig_arr, AUDIT_CONTEXT))
}

pub fn verify_audit_chain(
    public_key_hex: &str,
    entries: &[SignedAuditEntry],
) -> Result<(), PqcError> {
    let mut expected_prev = "0".repeat(64);
    for (idx, entry) in entries.iter().enumerate() {
        let expected_seq = u64::try_from(idx).map_err(|_| PqcError::InvalidLength)?;
        if entry.seq != expected_seq {
            return Err(PqcError::PolicyRejected(format!(
                "audit sequence gap at index {idx}: got {}",
                entry.seq
            )));
        }
        if entry.prev_hash_hex != expected_prev {
            return Err(PqcError::PolicyRejected(format!(
                "broken audit hash link at seq {}",
                entry.seq
            )));
        }
        if !verify_audit_entry(public_key_hex, entry)? {
            return Err(PqcError::PolicyRejected(format!(
                "invalid FIPS 204 signature at seq {}",
                entry.seq
            )));
        }
        expected_prev.clone_from(&entry.entry_hash_hex);
    }
    Ok(())
}

/// Sign an arbitrary payload with `ML-DSA-65` under an explicit [`SigDomain`] context.
pub fn sign_detached_in(
    domain: SigDomain,
    keypair: &AuditKeypair,
    payload: &[u8],
) -> Result<String, PqcError> {
    let sk_bytes = Zeroizing::new(hex::decode(&keypair.secret_key_hex)?);
    let mut sk_arr: [u8; SK_LEN] = sk_bytes
        .as_slice()
        .try_into()
        .map_err(|_| PqcError::InvalidLength)?;
    let sk = ml_dsa_65::PrivateKey::try_from_bytes(sk_arr)
        .map_err(|e| PqcError::Sign(e.to_string()))?;
    sk_arr.zeroize();
    let digest = sha3_256_hex(payload);
    let sig = sk
        .try_sign(digest.as_bytes(), domain.context_bytes())
        .map_err(|e| PqcError::Sign(e.to_string()))?;
    Ok(hex::encode(sig))
}

/// Verify an `ML-DSA-65` detached signature under an explicit [`SigDomain`] context.
pub fn verify_detached_in(
    domain: SigDomain,
    public_key_hex: &str,
    payload: &[u8],
    signature_hex: &str,
) -> Result<bool, PqcError> {
    let pk_bytes = hex::decode(public_key_hex.trim())?;
    let pk_arr: [u8; PK_LEN] = pk_bytes.try_into().map_err(|_| PqcError::InvalidLength)?;
    let pk = ml_dsa_65::PublicKey::try_from_bytes(pk_arr)
        .map_err(|_| PqcError::InvalidLength)?;
    let sig_bytes = hex::decode(signature_hex.trim())?;
    let sig_arr: [u8; SIG_LEN] = sig_bytes.try_into().map_err(|_| PqcError::InvalidLength)?;
    let digest = sha3_256_hex(payload);
    Ok(pk.verify(digest.as_bytes(), &sig_arr, domain.context_bytes()))
}

/// Verify an OIDC `RS256` JWT signature against an RSA JWK `(n, e)` (base64url without padding).
#[must_use]
pub fn verify_rs256_jwk(n_b64url: &str, e_b64url: &str, signing_input: &[u8], sig_b64url: &str) -> bool {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let Ok(n) = URL_SAFE_NO_PAD.decode(n_b64url.trim()) else { return false; };
    let Ok(e) = URL_SAFE_NO_PAD.decode(e_b64url.trim()) else { return false; };
    let Ok(sig) = URL_SAFE_NO_PAD.decode(sig_b64url.trim()) else { return false; };
    let key = aws_lc_rs::signature::RsaPublicKeyComponents { n: &n, e: &e };
    key.verify(&aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA256, signing_input, &sig).is_ok()
}

/// Verify a cartridge/bank/service manifest against Statera's compile-time pinned release pubkey
/// strictly under `SigDomain::Cartridge` (zero cross-domain fallback).
pub fn verify_pinned_release(payload: &[u8], signature_hex: &str) -> Result<bool, PqcError> {
    let pk = PINNED_RELEASE_PUBKEY_HEX.trim();
    verify_detached_in(SigDomain::Cartridge, pk, payload, signature_hex.trim())
}

/// Sign an arbitrary pack/manifest payload with `ML-DSA-65` (`SigDomain::Cartridge`).
pub fn sign_detached(keypair: &AuditKeypair, payload: &[u8]) -> Result<String, PqcError> {
    sign_detached_in(SigDomain::Cartridge, keypair, payload)
}

pub fn verify_detached(
    public_key_hex: &str,
    payload: &[u8],
    signature_hex: &str,
) -> Result<bool, PqcError> {
    verify_detached_in(SigDomain::Cartridge, public_key_hex, payload, signature_hex)
}

/// Compute replay-resistant timestamped HMAC-SHA256 over `"{unix_ts}.{body}"`.
pub fn compute_webhook_hmac_v2(secret: &[u8], unix_ts: i64, body: &[u8]) -> String {
    let mut msg = Vec::with_capacity(24 + body.len());
    msg.extend_from_slice(unix_ts.to_string().as_bytes());
    msg.push(b'.');
    msg.extend_from_slice(body);
    compute_hmac_sha256_hex(secret, &msg)
}

/// Verify timestamped HMAC-SHA256 rejecting captures older/newer than `max_skew_secs`.
pub fn verify_webhook_hmac_v2(
    secret: &[u8],
    unix_ts: i64,
    now_unix: i64,
    max_skew_secs: i64,
    body: &[u8],
    signature_hex: &str,
) -> bool {
    if max_skew_secs < 0 || now_unix.abs_diff(unix_ts) > u64::try_from(max_skew_secs).unwrap_or(0) {
        return false;
    }
    let mut msg = Vec::with_capacity(24 + body.len());
    msg.extend_from_slice(unix_ts.to_string().as_bytes());
    msg.push(b'.');
    msg.extend_from_slice(body);
    verify_hmac_sha256_hex(secret, &msg, signature_hex)
}

/// Compute HMAC-SHA256 hex digest using `aws-lc-rs` (for `statera.thread/1` companion webhooks).
pub fn compute_hmac_sha256_hex(secret: &[u8], body: &[u8]) -> String {
    let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, secret);
    let tag = aws_lc_rs::hmac::sign(&key, body);
    hex::encode(tag.as_ref())
}

/// Constant-time HMAC-SHA256 verification using `aws-lc-rs::hmac::verify`.
/// Rejects empty secrets unconditionally so unconfigured webhooks fail closed.
pub fn verify_hmac_sha256_hex(secret: &[u8], body: &[u8], signature_hex: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    let clean = signature_hex
        .trim()
        .strip_prefix("sha256=")
        .unwrap_or(signature_hex.trim());
    let Ok(sig_bytes) = hex::decode(clean) else {
        return false;
    };
    let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, secret);
    aws_lc_rs::hmac::verify(&key, body, &sig_bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use statera_core::security::admit_crypto_profile;

    use super::*;

    #[test]
    fn rustls_aws_lc_has_x25519_mlkem768() {
        assert!(rustls_supports_x25519_mlkem768());
        assert!(admit_crypto_profile(evaluate_live_pqc_profile(true)));
    }

    #[test]
    fn ml_dsa_65_audit_chain_detects_tampering() {
        let kp = generate_ml_dsa_65_keypair().expect("keygen");
        let zero = "0".repeat(64);
        let e0 = sign_audit_entry(&kp, 0, &zero, b"move#1:debit=11900,credit=11900").expect("sign0");
        let e1 = sign_audit_entry(&kp, 1, &e0.entry_hash_hex, b"move#2:reversal").expect("sign1");
        verify_audit_chain(&kp.public_key_hex, &[e0.clone(), e1.clone()]).expect("valid chain");

        let mut tampered = e1;
        tampered.payload_hash_hex = sha3_256_hex(b"tampered");
        assert!(verify_audit_chain(&kp.public_key_hex, &[e0, tampered]).is_err());
    }

    #[test]
    fn classical_age_recipient_is_rejected() {
        assert!(!is_valid_age1pq1_recipient(
            "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p"
        ));
    }

    #[test]
    fn empty_hmac_secret_is_always_rejected() {
        let sig = compute_hmac_sha256_hex(b"", b"payload");
        assert!(!verify_hmac_sha256_hex(b"", b"payload", &sig));
    }
}
