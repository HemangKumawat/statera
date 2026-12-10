//! Post-Quantum Encrypted Connector Secret Vault (`ML-KEM-1024 + X25519 + AES-256-GCM`).
//!
//! Replaces plaintext `connector_secrets.json` with an atomically persisted `0600` sealed vault
//! (`<vault_dir>/connector_secrets.pqvault`) backed by a local `0600` hybrid unseal identity
//! (`<vault_dir>/vault_unseal.pqkey`). Transparently migrates legacy plaintext JSON if present,
//! and NEVER wipes existing secrets on a read/parse/decrypt error.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use statera_core::CompanyId;
use statera_pqc::{
    load_or_create_pq_seal_keypair_0600, open_bytes_pq, seal_bytes_pq, write_0600_atomic,
};

use crate::db::StoreError;

const VAULT_PURPOSE: &str = "statera-connector-vault-v1";

fn pq_vault_path(vault_dir: &Path) -> PathBuf {
    vault_dir.join("connector_secrets.pqvault")
}

fn unseal_key_path(vault_dir: &Path) -> PathBuf {
    vault_dir.join("vault_unseal.pqkey")
}

fn legacy_json_path(vault_dir: &Path) -> PathBuf {
    vault_dir.join("connector_secrets.json")
}

fn load_secret_map(vault_dir: &Path) -> Result<HashMap<String, String>, StoreError> {
    let pq_path = pq_vault_path(vault_dir);
    match fs::read(&pq_path) {
        Ok(sealed) => {
            let kp = load_or_create_pq_seal_keypair_0600(&unseal_key_path(vault_dir))?;
            let plain = open_bytes_pq(&kp, VAULT_PURPOSE, &sealed)?;
            serde_json::from_slice(&plain).map_err(|e| {
                StoreError::Integrity(format!("corrupt PQ connector vault payload: {e}"))
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Transparent one-time read of legacy plaintext vault if present.
            let legacy = legacy_json_path(vault_dir);
            match fs::read_to_string(&legacy) {
                Ok(raw) => serde_json::from_str(&raw).map_err(|err| {
                    StoreError::Integrity(format!("corrupt legacy connector_secrets.json: {err}"))
                }),
                Err(le) if le.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
                Err(le) => Err(StoreError::Integrity(format!("read legacy vault: {le}"))),
            }
        }
        Err(e) => Err(StoreError::Integrity(format!("read PQ connector vault: {e}"))),
    }
}

/// Atomically save or delete a connector secret sealed with `ML-KEM-1024 + X25519 + AES-256-GCM`.
pub fn save_connector_secret_pq(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    secret_value: &str,
) -> Result<(), StoreError> {
    fs::create_dir_all(vault_dir).map_err(|e| StoreError::Integrity(format!("vault dir: {e}")))?;
    let mut map = load_secret_map(vault_dir)?;
    let key = format!("{company_id}:{slug}");
    if secret_value.trim().is_empty() {
        map.remove(&key);
    } else {
        map.insert(key, secret_value.trim().to_owned());
    }
    let kp = load_or_create_pq_seal_keypair_0600(&unseal_key_path(vault_dir))?;
    let plain = serde_json::to_vec(&map)?;
    let sealed = seal_bytes_pq(&kp.public_key(), VAULT_PURPOSE, &plain)?;
    write_0600_atomic(&pq_vault_path(vault_dir), &sealed)?;

    // Remove legacy plaintext file once sealed vault is durably committed on disk.
    let legacy = legacy_json_path(vault_dir);
    if legacy.is_file() {
        let _ = fs::remove_file(&legacy);
    }
    Ok(())
}

/// Read and decrypt a connector secret from the `ML-KEM-1024 + X25519` sealed vault.
pub fn read_connector_secret_pq(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
) -> Option<String> {
    let map = load_secret_map(vault_dir).ok()?;
    map.get(&format!("{company_id}:{slug}")).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_vault_seals_migrates_legacy_and_refuses_corrupt_wipe() {
        let dir = std::env::temp_dir().join(format!(
            "statera-pq-vault-test-{}",
            statera_pqc::random_token_hex(6).expect("tok")
        ));
        fs::create_dir_all(&dir).expect("mkdir");
        // Seed legacy plaintext JSON
        fs::write(legacy_json_path(&dir), r#"{"1:ai-anthropic-api":"sk-ant-legacy"}"#)
            .expect("legacy");
        assert_eq!(
            read_connector_secret_pq(&dir, 1, "ai-anthropic-api").as_deref(),
            Some("sk-ant-legacy")
        );
        // Writing a second secret seals both into PQ vault and removes plaintext JSON
        save_connector_secret_pq(&dir, 1, "openwa-whatsapp", "ow-secret-123").expect("save pq");
        assert!(!legacy_json_path(&dir).exists());
        assert!(pq_vault_path(&dir).is_file());
        let raw_on_disk = fs::read(pq_vault_path(&dir)).expect("raw");
        assert!(!String::from_utf8_lossy(&raw_on_disk).contains("ow-secret-123"));
        assert!(!String::from_utf8_lossy(&raw_on_disk).contains("sk-ant-legacy"));
        assert_eq!(
            read_connector_secret_pq(&dir, 1, "ai-anthropic-api").as_deref(),
            Some("sk-ant-legacy")
        );
        assert_eq!(
            read_connector_secret_pq(&dir, 1, "openwa-whatsapp").as_deref(),
            Some("ow-secret-123")
        );
        // Corrupting the PQ vault MUST return Err (never silently wipe existing secrets!)
        fs::write(pq_vault_path(&dir), b"corrupt-bytes").expect("corrupt");
        assert!(save_connector_secret_pq(&dir, 1, "pay-stripe", "sk_live_x").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
