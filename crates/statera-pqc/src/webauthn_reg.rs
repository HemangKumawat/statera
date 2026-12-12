//! `WebAuthn`/FIDO2 Registration (`webauthn.create` SPKI DER extraction for `ES256`, `EdDSA`,
//! and post-quantum `ML-DSA-65`) and W3C `WebAuthn` L3 Login Assertion verification supporting
//! both synced platform passkeys (`signCount = 0`) and hardware FIDO2 tokens.

use aws_lc_rs::digest::{SHA256, digest};
use fips204::ml_dsa_65::{self, PK_LEN, SIG_LEN};
use fips204::traits::{SerDes, Verifier};
use serde::Deserialize;
use statera_core::passkey_hospitality::check_webauthn_login_sign_count;

use crate::PqcError;
use crate::crypto_ops::{WebAuthnAlg, constant_time_eq};

/// Standard ASN.1 SPKI header for NIST P-256 (`secp256r1`) uncompressed public keys (26 bytes + 65 bytes = 91 bytes).
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
    0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// Standard ASN.1 SPKI header for `Ed25519` public keys (12 bytes + 32 bytes = 44 bytes).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

#[derive(Debug, Deserialize)]
struct ClientDataJson {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
}

#[derive(Debug, Clone)]
pub struct WebAuthnRegistrationInput<'a> {
    pub expected_challenge_b64url: &'a str,
    pub expected_origin: &'a str,
    pub expected_rp_id: &'a str,
    pub client_data_json: &'a [u8],
    pub authenticator_data: &'a [u8],
    pub public_key_spki_or_raw: &'a [u8],
    /// COSE algorithm identifier (`-7` = `ES256`, `-8` = `EdDSA`, `-49` = `ML-DSA-65`).
    pub cose_alg: i32,
}

#[derive(Debug, Clone)]
pub struct WebAuthnLoginAssertionInput<'a> {
    pub expected_challenge_b64url: &'a str,
    pub expected_origin: &'a str,
    pub expected_rp_id: &'a str,
    pub stored_sign_count: u64,
    pub allow_synced_zero_counter: bool,
    pub public_key_bytes: &'a [u8],
    pub alg: WebAuthnAlg,
    pub authenticator_data: &'a [u8],
    pub client_data_json: &'a [u8],
    pub signature: &'a [u8],
    pub require_user_verified: bool,
}

/// Extract raw verifying key bytes from browser `getPublicKey()` SPKI DER or raw key payload.
pub fn parse_webauthn_public_key(
    cose_alg: i32,
    spki_or_raw: &[u8],
) -> Result<(WebAuthnAlg, Vec<u8>), PqcError> {
    match cose_alg {
        -7 => {
            let raw = if spki_or_raw.len() == 91 && spki_or_raw.starts_with(&P256_SPKI_PREFIX) {
                &spki_or_raw[26..]
            } else if spki_or_raw.len() == 65 {
                spki_or_raw
            } else {
                return Err(PqcError::PolicyRejected(
                    "ES256 passkey must be 91-byte P-256 SPKI DER or 65-byte uncompressed point"
                        .to_owned(),
                ));
            };
            if raw[0] != 0x04 {
                return Err(PqcError::PolicyRejected(
                    "ES256 P-256 public key must be uncompressed (0x04 prefix)".to_owned(),
                ));
            }
            Ok((WebAuthnAlg::Es256, raw.to_vec()))
        }
        -8 => {
            let raw = if spki_or_raw.len() == 44 && spki_or_raw.starts_with(&ED25519_SPKI_PREFIX) {
                &spki_or_raw[12..]
            } else if spki_or_raw.len() == 32 {
                spki_or_raw
            } else {
                return Err(PqcError::PolicyRejected(
                    "EdDSA passkey must be 44-byte Ed25519 SPKI DER or 32-byte raw key".to_owned(),
                ));
            };
            Ok((WebAuthnAlg::EdDsa, raw.to_vec()))
        }
        -49 => {
            let arr: [u8; PK_LEN] = spki_or_raw.try_into().map_err(|_| {
                PqcError::PolicyRejected("ML-DSA-65 passkey must be 1952 raw public-key bytes".to_owned())
            })?;
            ml_dsa_65::PublicKey::try_from_bytes(arr)
                .map_err(|_| PqcError::PolicyRejected("corrupt ML-DSA-65 passkey public key".to_owned()))?;
            Ok((WebAuthnAlg::MlDsa65, spki_or_raw.to_vec()))
        }
        other => Err(PqcError::PolicyRejected(format!(
            "unsupported WebAuthn COSE algorithm {other} (supported: -7 ES256, -8 EdDSA, -49 ML-DSA-65)"
        ))),
    }
}

/// Verify a `WebAuthn` registration response (`navigator.credentials.create`) and return the
/// normalized `(WebAuthnAlg, raw_public_key_bytes, initial_sign_count)`.
pub fn verify_webauthn_registration_spki(
    inp: &WebAuthnRegistrationInput<'_>,
) -> Result<(WebAuthnAlg, Vec<u8>, u64), PqcError> {
    if inp.authenticator_data.len() < 37 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration authenticatorData too short (< 37 bytes)".to_owned(),
        ));
    }
    let cd: ClientDataJson = serde_json::from_slice(inp.client_data_json)
        .map_err(|e| PqcError::PolicyRejected(format!("invalid WebAuthn clientDataJSON: {e}")))?;
    if cd.kind != "webauthn.create" {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration requires type 'webauthn.create'".to_owned(),
        ));
    }
    if !constant_time_eq(cd.challenge.as_bytes(), inp.expected_challenge_b64url.as_bytes()) {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration challenge mismatch".to_owned(),
        ));
    }
    if cd.origin != inp.expected_origin {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration origin mismatch".to_owned(),
        ));
    }
    let rp_hash = digest(&SHA256, inp.expected_rp_id.as_bytes());
    if !constant_time_eq(&inp.authenticator_data[..32], rp_hash.as_ref()) {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration rpIdHash mismatch".to_owned(),
        ));
    }
    if (inp.authenticator_data[32] & 0x01) == 0 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn registration User Present (UP) flag not set".to_owned(),
        ));
    }
    let sign_count = u64::from(u32::from_be_bytes([
        inp.authenticator_data[33],
        inp.authenticator_data[34],
        inp.authenticator_data[35],
        inp.authenticator_data[36],
    ]));
    let (alg, raw_pk) = parse_webauthn_public_key(inp.cose_alg, inp.public_key_spki_or_raw)?;
    Ok((alg, raw_pk, sign_count))
}

/// Verify a `WebAuthn` login assertion (`webauthn.get`) using the Lean-4-proved
/// `check_webauthn_login_sign_count` rule (allowing synced passkeys that stay at `0` while
/// strictly enforcing monotonic increments and rejecting any counter rollback).
pub fn verify_webauthn_login_assertion(
    inp: &WebAuthnLoginAssertionInput<'_>,
) -> Result<u64, PqcError> {
    if inp.authenticator_data.len() < 37 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn authenticatorData too short (< 37 bytes)".to_owned(),
        ));
    }
    let cd: ClientDataJson = serde_json::from_slice(inp.client_data_json)
        .map_err(|e| PqcError::PolicyRejected(format!("invalid WebAuthn clientDataJSON: {e}")))?;
    if cd.kind != "webauthn.get" {
        return Err(PqcError::PolicyRejected("invalid WebAuthn type".to_owned()));
    }
    if !constant_time_eq(cd.challenge.as_bytes(), inp.expected_challenge_b64url.as_bytes()) {
        return Err(PqcError::PolicyRejected("WebAuthn challenge mismatch".to_owned()));
    }
    if cd.origin != inp.expected_origin {
        return Err(PqcError::PolicyRejected("WebAuthn origin mismatch".to_owned()));
    }
    let expected_rp_hash = digest(&SHA256, inp.expected_rp_id.as_bytes());
    if !constant_time_eq(&inp.authenticator_data[..32], expected_rp_hash.as_ref()) {
        return Err(PqcError::PolicyRejected("WebAuthn rpIdHash mismatch".to_owned()));
    }
    let flags = inp.authenticator_data[32];
    if (flags & 0x01) == 0 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn User Present (UP) flag not set".to_owned(),
        ));
    }
    if inp.require_user_verified && (flags & 0x04) == 0 {
        return Err(PqcError::PolicyRejected(
            "WebAuthn User Verified (UV) flag required".to_owned(),
        ));
    }
    let new_sign_count = u64::from(u32::from_be_bytes([
        inp.authenticator_data[33],
        inp.authenticator_data[34],
        inp.authenticator_data[35],
        inp.authenticator_data[36],
    ]));
    if !check_webauthn_login_sign_count(
        inp.stored_sign_count,
        new_sign_count,
        inp.allow_synced_zero_counter,
    ) {
        return Err(PqcError::PolicyRejected(format!(
            "WebAuthn signCount replay/rollback detected (stored={}, got={new_sign_count})",
            inp.stored_sign_count
        )));
    }
    let cd_hash = digest(&SHA256, inp.client_data_json);
    let mut signed_msg = Vec::with_capacity(inp.authenticator_data.len() + 32);
    signed_msg.extend_from_slice(inp.authenticator_data);
    signed_msg.extend_from_slice(cd_hash.as_ref());

    match inp.alg {
        WebAuthnAlg::MlDsa65 => {
            let pk_arr: [u8; PK_LEN] = inp
                .public_key_bytes
                .try_into()
                .map_err(|_| PqcError::PolicyRejected("invalid ML-DSA-65 pubkey".to_owned()))?;
            let pk = ml_dsa_65::PublicKey::try_from_bytes(pk_arr)
                .map_err(|_| PqcError::PolicyRejected("corrupt ML-DSA-65 pubkey".to_owned()))?;
            let sig_arr: [u8; SIG_LEN] = inp
                .signature
                .try_into()
                .map_err(|_| PqcError::PolicyRejected("invalid ML-DSA-65 signature".to_owned()))?;
            if !pk.verify(&signed_msg, &sig_arr, &[]) {
                return Err(PqcError::PolicyRejected(
                    "WebAuthn ML-DSA-65 cryptographic signature invalid".to_owned(),
                ));
            }
        }
        WebAuthnAlg::Es256 | WebAuthnAlg::EdDsa => {
            let verify_alg: &'static dyn aws_lc_rs::signature::VerificationAlgorithm = match inp.alg {
                WebAuthnAlg::Es256 => &aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1,
                WebAuthnAlg::EdDsa => &aws_lc_rs::signature::ED25519,
                WebAuthnAlg::MlDsa65 => unreachable!(),
            };
            let pub_key =
                aws_lc_rs::signature::UnparsedPublicKey::new(verify_alg, inp.public_key_bytes);
            pub_key.verify(&signed_msg, inp.signature).map_err(|_| {
                PqcError::PolicyRejected("WebAuthn cryptographic signature invalid".to_owned())
            })?;
        }
    }
    Ok(new_sign_count)
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::signature::{
        ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _,
    };

    use super::*;
    use crate::random_token_b64url;

    #[test]
    fn es256_spki_registration_and_synced_passkey_login_roundtrip() {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
            .expect("p256 pkcs8");
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref())
            .expect("p256 keypair");
        let mut spki = P256_SPKI_PREFIX.to_vec();
        spki.extend_from_slice(kp.public_key().as_ref());
        assert_eq!(spki.len(), 91);

        let challenge = random_token_b64url(24).expect("ch");
        let origin = "https://statera.local";
        let rp_id = "statera.local";
        let reg_cd = format!(
            "{{\"type\":\"webauthn.create\",\"challenge\":\"{challenge}\",\"origin\":\"{origin}\"}}"
        );
        let rp_hash = digest(&SHA256, rp_id.as_bytes());
        let mut auth_data = Vec::with_capacity(37);
        auth_data.extend_from_slice(rp_hash.as_ref());
        auth_data.push(0x45); // UP | UV | AT
        auth_data.extend_from_slice(&0_u32.to_be_bytes());

        let (alg, raw_pk, sc) = verify_webauthn_registration_spki(&WebAuthnRegistrationInput {
            expected_challenge_b64url: &challenge,
            expected_origin: origin,
            expected_rp_id: rp_id,
            client_data_json: reg_cd.as_bytes(),
            authenticator_data: &auth_data,
            public_key_spki_or_raw: &spki,
            cose_alg: -7,
        })
        .expect("register ES256 SPKI");
        assert_eq!(alg, WebAuthnAlg::Es256);
        assert_eq!(raw_pk.len(), 65);
        assert_eq!(sc, 0);

        // Login with synced passkey (signCount = 0 -> 0) MUST succeed
        let login_challenge = random_token_b64url(24).expect("login ch");
        let login_client_data = format!(
            "{{\"type\":\"webauthn.get\",\"challenge\":\"{login_challenge}\",\"origin\":\"{origin}\"}}"
        );
        let mut login_ad = Vec::with_capacity(37);
        login_ad.extend_from_slice(rp_hash.as_ref());
        login_ad.push(0x05);
        login_ad.extend_from_slice(&0_u32.to_be_bytes());
        let mut msg = login_ad.clone();
        msg.extend_from_slice(digest(&SHA256, login_client_data.as_bytes()).as_ref());
        let sig = kp.sign(&rng, &msg).expect("sign");

        let next_sc = verify_webauthn_login_assertion(&WebAuthnLoginAssertionInput {
            expected_challenge_b64url: &login_challenge,
            expected_origin: origin,
            expected_rp_id: rp_id,
            stored_sign_count: 0,
            allow_synced_zero_counter: true,
            public_key_bytes: &raw_pk,
            alg,
            authenticator_data: &login_ad,
            client_data_json: login_client_data.as_bytes(),
            signature: sig.as_ref(),
            require_user_verified: true,
        })
        .expect("synced passkey login");
        assert_eq!(next_sc, 0);

        // Hardware rollback (stored=5, got=0) MUST fail even with allow_synced_zero_counter=true!
        assert!(verify_webauthn_login_assertion(&WebAuthnLoginAssertionInput {
            expected_challenge_b64url: &login_challenge,
            expected_origin: origin,
            expected_rp_id: rp_id,
            stored_sign_count: 5,
            allow_synced_zero_counter: true,
            public_key_bytes: &raw_pk,
            alg,
            authenticator_data: &login_ad,
            client_data_json: login_client_data.as_bytes(),
            signature: sig.as_ref(),
            require_user_verified: true,
        })
        .is_err());
    }
}
