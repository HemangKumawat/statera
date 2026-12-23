//! Native Hybrid Post-Quantum Streaming Envelope Encryption (`STPQ1`):
//! **`ML-KEM-1024` (NIST FIPS 203 Category 5) + `X25519` Hybrid KEM + `SHA3-256` Combiner +
//! `AES-256-GCM` 64 KiB Streaming AEAD** (`#![forbid(unsafe_code)]`, zero external binaries).
//!
//! Used for:
//! - Encrypted `0600` external connector secret vaults (`connector_secrets.pqvault`)
//! - Post-Quantum encrypted database backups (HTTP 1-click download & CLI `statera backup`)
//! - Atomic `0600` keyfile writes with `create_new`, `sync_all`, rename, and parent-dir fsync.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, EphemeralPrivateKey, PrivateKey, UnparsedPublicKey};
use aws_lc_rs::kem::{self, Ciphertext, DecapsulationKey, EncapsulationKey};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};
use zeroize::{Zeroize, Zeroizing};

use crate::PqcError;
use crate::secret_io::write_0600_create_new_atomic;

const MAGIC: &[u8; 6] = b"STPQ1\0";
const MLKEM1024_CT_LEN: usize = 1568;
const X25519_PK_LEN: usize = 32;
const CHUNK_PLAIN_MAX: usize = 64 * 1024;
const GCM_TAG_LEN: usize = 16;

/// Public hybrid recipient (`ML-KEM-1024` encapsulation key + `X25519` public key).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PqSealPublicKey {
    pub key_id: String,
    pub mlkem1024_ek_hex: String,
    pub x25519_pk_hex: String,
}

/// Full hybrid unsealing keypair (never prints secret material; zeroized on drop).
#[derive(Clone, Serialize, Deserialize)]
pub struct PqSealKeypair {
    pub key_id: String,
    pub mlkem1024_ek_hex: String,
    pub mlkem1024_dk_hex: String,
    pub x25519_pk_hex: String,
    pub x25519_sk_hex: String,
}

impl PqSealKeypair {
    pub fn public_key(&self) -> PqSealPublicKey {
        PqSealPublicKey {
            key_id: self.key_id.clone(),
            mlkem1024_ek_hex: self.mlkem1024_ek_hex.clone(),
            x25519_pk_hex: self.x25519_pk_hex.clone(),
        }
    }
}

impl Drop for PqSealKeypair {
    fn drop(&mut self) {
        self.mlkem1024_dk_hex.zeroize();
        self.x25519_sk_hex.zeroize();
    }
}

impl std::fmt::Debug for PqSealKeypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PqSealKeypair")
            .field("key_id", &self.key_id)
            .field("mlkem1024_ek_prefix", &self.mlkem1024_ek_hex.get(..16))
            .field("x25519_pk_prefix", &self.x25519_pk_hex.get(..16))
            .field("mlkem1024_dk_hex", &"[REDACTED]")
            .field("x25519_sk_hex", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

/// Generate a fresh Hybrid `ML-KEM-1024` + `X25519` sealing keypair.
pub fn generate_pq_seal_keypair() -> Result<PqSealKeypair, PqcError> {
    let dk = DecapsulationKey::generate(&kem::ML_KEM_1024)
        .map_err(|_| PqcError::Keygen("FIPS 203 KEM keygen failed".to_owned()))?;
    let dk_bytes = dk
        .key_bytes()
        .map_err(|_| PqcError::Keygen("FIPS 203 KEM dk export failed".to_owned()))?;
    let ek = dk
        .encapsulation_key()
        .map_err(|_| PqcError::Keygen("FIPS 203 KEM ek derive failed".to_owned()))?;
    let ek_bytes = ek
        .key_bytes()
        .map_err(|_| PqcError::Keygen("FIPS 203 KEM ek export failed".to_owned()))?;

    let mut x_sk = Zeroizing::new([0_u8; 32]);
    aws_lc_rs::rand::fill(x_sk.as_mut())
        .map_err(|_| PqcError::Keygen("X25519 CSPRNG failed".to_owned()))?;
    let x_priv = PrivateKey::from_private_key(&agreement::X25519, x_sk.as_ref())
        .map_err(|_| PqcError::Keygen("X25519 key init failed".to_owned()))?;
    let x_pub = x_priv
        .compute_public_key()
        .map_err(|_| PqcError::Keygen("X25519 pubkey failed".to_owned()))?;

    let mut fp_hasher = Sha3_256::new();
    fp_hasher.update(ek_bytes.as_ref());
    fp_hasher.update(x_pub.as_ref());
    let fp = hex::encode(fp_hasher.finalize());
    let key_id = format!("pqseal-{}", &fp[..16]);

    Ok(PqSealKeypair {
        key_id,
        mlkem1024_ek_hex: hex::encode(ek_bytes.as_ref()),
        mlkem1024_dk_hex: hex::encode(dk_bytes.as_ref()),
        x25519_pk_hex: hex::encode(x_pub.as_ref()),
        x25519_sk_hex: hex::encode(x_sk.as_ref()),
    })
}

fn reject_symlink_keyfile(path: &Path) -> Result<(), PqcError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => Err(PqcError::Keygen(format!(
            "refusing to read or create seal key at symlink {}",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(PqcError::Io(e)),
    }
}

/// Read an existing `0600` Hybrid `ML-KEM-1024 + X25519` keypair without creating one if missing.
pub fn load_pq_seal_keypair_readonly(path: &Path) -> Result<PqSealKeypair, PqcError> {
    reject_symlink_keyfile(path)?;
    let raw = crate::secret_io::read_file_nofollow_0600(path, false)?;
    serde_json::from_slice(&raw)
        .map_err(|e| PqcError::Keygen(format!("parse backup seal keyfile failed: {e}")))
}

/// Load or atomically generate a `0600` Hybrid `ML-KEM-1024 + X25519` keypair at `path`
/// using non-overwriting `create_new` + `hard_link` and `O_NOFOLLOW` fd reads/fchmod so symlinks
/// and concurrent callers can never clobber or hijack the keyfile.
pub fn load_or_create_pq_seal_keypair_0600(path: &Path) -> Result<PqSealKeypair, PqcError> {
    reject_symlink_keyfile(path)?;
    match crate::secret_io::read_file_nofollow_0600(path, true) {
        Ok(raw) => serde_json::from_slice(&raw)
            .map_err(|e| PqcError::Keygen(format!("parse backup seal keyfile failed: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let kp = generate_pq_seal_keypair()?;
            let json_bytes = Zeroizing::new(
                serde_json::to_vec_pretty(&kp)
                    .map_err(|err| PqcError::Keygen(format!("serialize backup seal key: {err}")))?,
            );
            if write_0600_create_new_atomic(path, &json_bytes)? {
                Ok(kp)
            } else {
                reject_symlink_keyfile(path)?;
                let raw = crate::secret_io::read_file_nofollow_0600(path, true)?;
                serde_json::from_slice(&raw)
                    .map_err(|err| PqcError::Keygen(format!("parse backup seal keyfile failed: {err}")))
            }
        }
        Err(e) => Err(PqcError::Io(e)),
    }
}

fn combine_hybrid_key(
    purpose: &str,
    ss_mlkem: &[u8],
    ss_x25519: &[u8],
    ct_mlkem: &[u8],
    eph_x25519_pk: &[u8],
    recip_mlkem_ek: &[u8],
    recip_x25519_pk: &[u8],
) -> Zeroizing<[u8; 32]> {
    let mut h = Sha3_256::new();
    for part in [
        b"statera-seal/v1".as_slice(),
        purpose.as_bytes(),
        ss_mlkem,
        ss_x25519,
        ct_mlkem,
        eph_x25519_pk,
        recip_mlkem_ek,
        recip_x25519_pk,
    ] {
        let len_u64 = u64::try_from(part.len()).unwrap_or(0);
        h.update(len_u64.to_le_bytes());
        h.update(part);
    }
    let out = h.finalize();
    let mut key = Zeroizing::new([0_u8; 32]);
    key.copy_from_slice(&out);
    key
}

fn chunk_nonce(counter: u64, is_final: bool) -> [u8; 12] {
    let mut n = [0_u8; 12];
    n[..8].copy_from_slice(&counter.to_le_bytes());
    n[11] = u8::from(is_final);
    n
}

/// Stream-encrypt `src` into `dst` under `recipient` (`ML-KEM-1024 + X25519 + AES-256-GCM`).
/// Returns the lowercase `SHA3-256` hex digest of the sealed ciphertext stream.
pub fn seal_stream_pq(
    recipient: &PqSealPublicKey,
    purpose: &str,
    mut src: impl Read,
    mut dst: impl Write,
) -> Result<String, PqcError> {
    let purpose_bytes = purpose.as_bytes();
    let purpose_len = u16::try_from(purpose_bytes.len())
        .map_err(|_| PqcError::PolicyRejected("seal purpose exceeds 65535 bytes".to_owned()))?;

    let recip_ek_bytes = hex::decode(&recipient.mlkem1024_ek_hex)?;
    let recip_x_bytes = hex::decode(&recipient.x25519_pk_hex)?;
    let ek = EncapsulationKey::new(&kem::ML_KEM_1024, &recip_ek_bytes)
        .map_err(|_| PqcError::PolicyRejected("invalid FIPS 203 public key".to_owned()))?;
    let (ct_mlkem, ss_mlkem) = ek
        .encapsulate()
        .map_err(|_| PqcError::Keygen("FIPS 203 encapsulate failed".to_owned()))?;

    let rng = aws_lc_rs::rand::SystemRandom::new();
    let ephemeral_priv = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
        .map_err(|_| PqcError::Keygen("ephemeral X25519 failed".to_owned()))?;
    let eph_pk = ephemeral_priv
        .compute_public_key()
        .map_err(|_| PqcError::Keygen("ephemeral X25519 pubkey failed".to_owned()))?;
    let ss_x25519: Zeroizing<Vec<u8>> = agreement::agree_ephemeral(
        ephemeral_priv,
        UnparsedPublicKey::new(&agreement::X25519, &recip_x_bytes),
        PqcError::PolicyRejected("X25519 agreement failed".to_owned()),
        |shared| Ok(Zeroizing::new(shared.to_vec())),
    )?;

    let aead_key_bytes = combine_hybrid_key(
        purpose,
        ss_mlkem.as_ref(),
        ss_x25519.as_ref(),
        ct_mlkem.as_ref(),
        eph_pk.as_ref(),
        &recip_ek_bytes,
        &recip_x_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, aead_key_bytes.as_ref())
        .map_err(|_| PqcError::Keygen("AES-256-GCM key init failed".to_owned()))?;
    let aead_key = LessSafeKey::new(unbound);

    let mut header = Vec::with_capacity(8 + purpose_bytes.len() + MLKEM1024_CT_LEN + X25519_PK_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&purpose_len.to_le_bytes());
    header.extend_from_slice(purpose_bytes);
    header.extend_from_slice(ct_mlkem.as_ref());
    header.extend_from_slice(eph_pk.as_ref());
    let header_aad_hash = Sha3_256::digest(&header);

    let mut stream_hasher = Sha3_256::new();
    dst.write_all(&header)?;
    stream_hasher.update(&header);

    let mut read_buf = Zeroizing::new(vec![0_u8; CHUNK_PLAIN_MAX]);
    let mut counter: u64 = 0;
    loop {
        let mut filled = 0_usize;
        while filled < CHUNK_PLAIN_MAX {
            let n = src.read(&mut read_buf[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        let is_final = filled < CHUNK_PLAIN_MAX;
        let mut chunk = Vec::with_capacity(filled + GCM_TAG_LEN);
        chunk.extend_from_slice(&read_buf[..filled]);
        let nonce = Nonce::assume_unique_for_key(chunk_nonce(counter, is_final));
        aead_key
            .seal_in_place_append_tag(nonce, Aad::from(header_aad_hash.as_slice()), &mut chunk)
            .map_err(|_| PqcError::BackupFailed("AES-256-GCM chunk seal failed".to_owned()))?;
        let ct_len = u32::try_from(chunk.len())
            .map_err(|_| PqcError::BackupFailed("chunk length overflow".to_owned()))?;
        dst.write_all(&ct_len.to_le_bytes())?;
        dst.write_all(&chunk)?;
        stream_hasher.update(ct_len.to_le_bytes());
        stream_hasher.update(&chunk);
        counter = counter
            .checked_add(1)
            .ok_or_else(|| PqcError::BackupFailed("stream chunk counter overflow".to_owned()))?;
        if is_final {
            break;
        }
    }
    Ok(hex::encode(stream_hasher.finalize()))
}

/// Stream-decrypt a `STPQ1` sealed stream verifying purpose, hybrid KEM, AEAD tags, and final EOF.
pub fn open_stream_pq(
    keypair: &PqSealKeypair,
    expected_purpose: &str,
    mut src: impl Read,
    mut dst: impl Write,
) -> Result<(), PqcError> {
    let mut fixed = [0_u8; 8];
    src.read_exact(&mut fixed)
        .map_err(|_| PqcError::PolicyRejected("truncated STPQ1 header".to_owned()))?;
    if &fixed[..6] != MAGIC {
        return Err(PqcError::PolicyRejected("invalid STPQ1 magic".to_owned()));
    }
    let purpose_len = usize::from(u16::from_le_bytes([fixed[6], fixed[7]]));
    let mut purpose_buf = vec![0_u8; purpose_len];
    src.read_exact(&mut purpose_buf)
        .map_err(|_| PqcError::PolicyRejected("truncated STPQ1 purpose".to_owned()))?;
    if purpose_buf.as_slice() != expected_purpose.as_bytes() {
        return Err(PqcError::PolicyRejected("STPQ1 purpose mismatch".to_owned()));
    }
    let mut ct_mlkem = vec![0_u8; MLKEM1024_CT_LEN];
    let mut eph_pk = [0_u8; X25519_PK_LEN];
    src.read_exact(&mut ct_mlkem)
        .map_err(|_| PqcError::PolicyRejected("truncated FIPS 203 ciphertext".to_owned()))?;
    src.read_exact(&mut eph_pk)
        .map_err(|_| PqcError::PolicyRejected("truncated X25519 public key".to_owned()))?;

    let mut header = Vec::with_capacity(8 + purpose_len + MLKEM1024_CT_LEN + X25519_PK_LEN);
    header.extend_from_slice(&fixed);
    header.extend_from_slice(&purpose_buf);
    header.extend_from_slice(&ct_mlkem);
    header.extend_from_slice(&eph_pk);
    let header_aad_hash = Sha3_256::digest(&header);

    let dk_bytes = Zeroizing::new(hex::decode(&keypair.mlkem1024_dk_hex)?);
    let ek_bytes = hex::decode(&keypair.mlkem1024_ek_hex)?;
    let x25519_priv_bytes = Zeroizing::new(hex::decode(&keypair.x25519_sk_hex)?);
    let x_pk_bytes = hex::decode(&keypair.x25519_pk_hex)?;

    let dk = DecapsulationKey::new(&kem::ML_KEM_1024, dk_bytes.as_ref())
        .map_err(|_| PqcError::PolicyRejected("invalid FIPS 203 secret key".to_owned()))?;
    let ss_mlkem = dk
        .decapsulate(Ciphertext::from(ct_mlkem.as_slice()))
        .map_err(|_| PqcError::PolicyRejected("FIPS 203 decapsulation failed".to_owned()))?;

    let x_priv = PrivateKey::from_private_key(&agreement::X25519, x25519_priv_bytes.as_ref())
        .map_err(|_| PqcError::PolicyRejected("invalid X25519 secret key".to_owned()))?;
    let ss_x25519: Zeroizing<Vec<u8>> = agreement::agree(
        &x_priv,
        UnparsedPublicKey::new(&agreement::X25519, &eph_pk),
        PqcError::PolicyRejected("X25519 agreement failed".to_owned()),
        |shared| Ok(Zeroizing::new(shared.to_vec())),
    )?;

    let aead_key_bytes = combine_hybrid_key(
        expected_purpose,
        ss_mlkem.as_ref(),
        ss_x25519.as_ref(),
        &ct_mlkem,
        &eph_pk,
        &ek_bytes,
        &x_pk_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, aead_key_bytes.as_ref())
        .map_err(|_| PqcError::Keygen("AES-256-GCM key init failed".to_owned()))?;
    let aead_key = LessSafeKey::new(unbound);

    let mut counter: u64 = 0;
    loop {
        let mut len_buf = [0_u8; 4];
        src.read_exact(&mut len_buf)
            .map_err(|_| PqcError::PolicyRejected("truncated STPQ1 stream (missing final chunk)".to_owned()))?;
        let chunk_len = usize::try_from(u32::from_le_bytes(len_buf))
            .map_err(|_| PqcError::PolicyRejected("invalid chunk length".to_owned()))?;
        if !(GCM_TAG_LEN..=CHUNK_PLAIN_MAX + GCM_TAG_LEN).contains(&chunk_len) {
            return Err(PqcError::PolicyRejected("chunk length out of bounds".to_owned()));
        }
        let mut chunk = Zeroizing::new(vec![0_u8; chunk_len]);
        src.read_exact(&mut chunk)
            .map_err(|_| PqcError::PolicyRejected("truncated STPQ1 chunk".to_owned()))?;

        // Try non-final nonce first unless smaller than full chunk; verify final flag on last chunk.
        let non_final_res = if chunk_len == CHUNK_PLAIN_MAX + GCM_TAG_LEN {
            let mut copy = Zeroizing::new(chunk.to_vec());
            aead_key
                .open_in_place(
                    Nonce::assume_unique_for_key(chunk_nonce(counter, false)),
                    Aad::from(header_aad_hash.as_slice()),
                    &mut copy,
                )
                .ok()
                .map(|pt| Zeroizing::new(pt.to_vec()))
        } else {
            None
        };
        if let Some(pt) = non_final_res {
            dst.write_all(&pt)?;
            counter = counter
                .checked_add(1)
                .ok_or_else(|| PqcError::PolicyRejected("chunk counter overflow".to_owned()))?;
            continue;
        }
        let pt = aead_key
            .open_in_place(
                Nonce::assume_unique_for_key(chunk_nonce(counter, true)),
                Aad::from(header_aad_hash.as_slice()),
                &mut chunk,
            )
            .map_err(|_| PqcError::PolicyRejected("STPQ1 AEAD tag verification failed".to_owned()))?;
        dst.write_all(pt)?;
        let mut extra = [0_u8; 1];
        if src.read(&mut extra)? != 0 {
            return Err(PqcError::PolicyRejected("trailing bytes after STPQ1 final chunk".to_owned()));
        }
        break;
    }
    Ok(())
}

pub fn seal_bytes_pq(
    recipient: &PqSealPublicKey,
    purpose: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, PqcError> {
    let mut out = Vec::with_capacity(plaintext.len() + 1700);
    let _ = seal_stream_pq(recipient, purpose, Cursor::new(plaintext), &mut out)?;
    Ok(out)
}

pub fn open_bytes_pq(
    keypair: &PqSealKeypair,
    expected_purpose: &str,
    sealed: &[u8],
) -> Result<Vec<u8>, PqcError> {
    let mut out = Vec::new();
    open_stream_pq(keypair, expected_purpose, Cursor::new(sealed), &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_mlkem1024_x25519_seal_open_roundtrip_and_tamper_reject() {
        let kp = generate_pq_seal_keypair().expect("keygen");
        let pubk = kp.public_key();
        // Test multi-chunk (> 64 KiB) + empty payload
        let big_plain: Vec<u8> = (0..150_000_usize).map(|i| u8::try_from(i % 251).unwrap_or(0)).collect();
        let sealed = seal_bytes_pq(&pubk, "backup", &big_plain).expect("seal big");
        let opened = open_bytes_pq(&kp, "backup", &sealed).expect("open big");
        assert_eq!(opened, big_plain);

        // Wrong purpose MUST fail
        assert!(open_bytes_pq(&kp, "vault", &sealed).is_err());

        // Single bit flip in ciphertext MUST fail
        let mut flipped = sealed.clone();
        let last = flipped.len() - 5;
        flipped[last] ^= 0x01;
        assert!(open_bytes_pq(&kp, "backup", &flipped).is_err());

        // Truncated stream MUST fail
        assert!(open_bytes_pq(&kp, "backup", &sealed[..sealed.len() - 32]).is_err());

        // Empty payload roundtrip
        let empty_sealed = seal_bytes_pq(&pubk, "vault", b"").expect("seal empty");
        assert_eq!(open_bytes_pq(&kp, "vault", &empty_sealed).expect("open empty"), b"");
    }
}
