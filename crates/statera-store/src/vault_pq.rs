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
    load_or_create_pq_seal_keypair_0600, load_pq_seal_keypair_readonly, open_bytes_pq,
    seal_bytes_pq, write_0600_atomic,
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
    match statera_pqc::read_file_nofollow_0600(&pq_path, false) {
        Ok(sealed) => {
            let kp = load_pq_seal_keypair_readonly(&unseal_key_path(vault_dir))?;
            let plain = statera_pqc::Zeroizing::new(open_bytes_pq(&kp, VAULT_PURPOSE, &sealed)?);
            serde_json::from_slice(&plain).map_err(|e| StoreError::Io(format!("corrupt PQ connector vault payload: {e}")))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let legacy = legacy_json_path(vault_dir);
            match statera_pqc::read_file_nofollow_0600(&legacy, false) {
                Ok(raw) => serde_json::from_slice(&raw).map_err(|err| StoreError::Io(format!("corrupt legacy connector_secrets.json: {err}"))),
                Err(le) if le.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
                Err(le) => Err(StoreError::Io(format!("read legacy vault: {le}"))),
            }
        }
        Err(e) => Err(StoreError::Io(format!("read PQ connector vault: {e}"))),
    }
}

struct VaultFileLock(fs::File);
impl Drop for VaultFileLock {
    fn drop(&mut self) {
        // OS releases advisory flock on file handle drop; never unlink the persistent lock inode.
        let _ = self.0.unlock();
    }
}

fn acquire_vault_lock(vault_dir: &Path) -> Result<VaultFileLock, StoreError> {
    let lock_path = vault_dir.join(".pqvault.lock");
    if let Ok(m) = fs::symlink_metadata(&lock_path) && m.file_type().is_symlink() {
        return Err(StoreError::Integrity("refusing symlink at encrypted vault lockfile".to_owned()));
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts.open(&lock_path).map_err(|e| StoreError::Io(format!("open encrypted vault lock: {e}")))?;
    if !file.metadata().map_err(|e| StoreError::Io(format!("stat encrypted vault lock: {e}")))?.file_type().is_file() {
        return Err(StoreError::Io("encrypted vault lock is not a regular file".to_owned()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|e| StoreError::Io(format!("fchmod 0600 encrypted vault lock: {e}")))?;
    }
    file.lock().map_err(|e| StoreError::Conflict(format!("acquire exclusive encrypted vault lock: {e}")))?;
    Ok(VaultFileLock(file))
}

fn ensure_vault_dir_0700(vault_dir: &Path) -> Result<(), StoreError> {
    if let Ok(m) = fs::symlink_metadata(vault_dir) && m.file_type().is_symlink() {
        return Err(StoreError::Io("refusing symlink at encrypted vault directory".to_owned()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
        fs::DirBuilder::new().recursive(true).mode(0o700).create(vault_dir)
            .map_err(|e| StoreError::Io(format!("create 0700 vault dir: {e}")))?;
        let dir_f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(vault_dir)
            .map_err(|e| StoreError::Io(format!("open vault dir (O_NOFOLLOW|O_DIRECTORY): {e}")))?;
        dir_f.set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|e| StoreError::Io(format!("fchmod 0700 vault dir: {e}")))?;
        let mode = dir_f.metadata().map_err(|e| StoreError::Io(format!("fstat vault dir: {e}")))?.permissions().mode() & 0o777;
        if mode != 0o700 { return Err(StoreError::Io(format!("vault dir permissions expected 0700, got {mode:04o}"))); }
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(vault_dir).map_err(|e| StoreError::Io(format!("vault dir: {e}")))?;
    }
    Ok(())
}

fn save_connector_secret_pq_locked(
    vault_dir: &Path, company_id: CompanyId, slug: &str, secret_value: &str,
) -> Result<(), StoreError> {
    let mut map = load_secret_map(vault_dir)?;
    let key = format!("{company_id}:{}", slug.trim().to_ascii_lowercase());
    if secret_value.trim().is_empty() { map.remove(&key); } else { map.insert(key, secret_value.trim().to_owned()); }
    let kp = load_or_create_pq_seal_keypair_0600(&unseal_key_path(vault_dir))?;
    let plain = statera_pqc::Zeroizing::new(serde_json::to_vec(&map)?);
    let sealed = seal_bytes_pq(&kp.public_key(), VAULT_PURPOSE, &plain)?;
    write_0600_atomic(&pq_vault_path(vault_dir), &sealed)?;
    let legacy = legacy_json_path(vault_dir);
    if legacy.is_file() { let _ = fs::remove_file(&legacy); }
    Ok(())
}

/// Atomically save or delete a connector secret sealed with `ML-KEM-1024 + X25519 + AES-256-GCM`.
pub fn save_connector_secret_pq(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    secret_value: &str,
) -> Result<(), StoreError> {
    ensure_vault_dir_0700(vault_dir)?;
    let _lock = acquire_vault_lock(vault_dir)?;
    save_connector_secret_pq_locked(vault_dir, company_id, slug, secret_value)
}

/// Verify that if `connector_secrets.pqvault` exists on disk, it decrypts cleanly using the
/// existing `vault_unseal.pqkey` without auto-generating a replacement key.
pub fn verify_connector_vault_readable(vault_dir: &Path) -> Result<usize, StoreError> {
    let pq_path = pq_vault_path(vault_dir);
    let sealed = match statera_pqc::read_file_nofollow_0600(&pq_path, false) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(StoreError::Io(format!("read encrypted connector vault: {e}"))),
    };
    let kp = load_pq_seal_keypair_readonly(&unseal_key_path(vault_dir))
        .map_err(|e| StoreError::Io(format!("missing or unreadable vault unseal key: {e}")))?;
    let plain = statera_pqc::Zeroizing::new(open_bytes_pq(&kp, VAULT_PURPOSE, &sealed)?);
    let map: HashMap<String, String> = serde_json::from_slice(&plain)
        .map_err(|e| StoreError::Io(format!("corrupt encrypted connector vault payload: {e}")))?;
    Ok(map.len())
}

/// Read and decrypt a connector secret from the `ML-KEM-1024 + X25519` sealed vault, returning
/// structured errors when the vault exists but cannot be unsealed or parsed.
pub fn try_read_connector_secret_pq(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
) -> Result<Option<String>, StoreError> {
    let map = load_secret_map(vault_dir)?;
    Ok(map.get(&format!("{company_id}:{}", slug.trim().to_ascii_lowercase())).cloned())
}

/// Read and decrypt a connector secret from the `ML-KEM-1024 + X25519` sealed vault.
/// Surfaces unexpected vault/decryption errors visibly to stderr rather than silently hiding them.
pub fn read_connector_secret_pq(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
) -> Option<String> {
    match try_read_connector_secret_pq(vault_dir, company_id, slug) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[vault_pq] failed to decrypt connector secret '{slug}' for company {company_id}: {e}");
            None
        }
    }
}

/// True when a string equals any redaction/vault placeholder sentinel (after trimming whitespace).
#[must_use]
pub fn is_redacted_sentinel(raw: &str) -> bool {
    let u = raw.trim().to_ascii_uppercase();
    u == "[VAULT]" || u == "[REDACTED]" || u == "***REDACTED***" || u.contains("[REDACTED]") || u.contains("[VAULT]")
}

/// Canonical predicate for sensitive JSON configuration keys across banking, TSE, and transports.
#[must_use]
pub fn is_secret_config_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    if matches!(k.as_str(), "bsi_cert_id" | "certification_id" | "tse_cert_id") {
        return false;
    }
    k.contains("secret") || k.contains("password") || k.contains("pass")
        || k.contains("pin") || k.contains("puk") || k.contains("token")
        || k.contains("key") || k.contains("bearer") || k.contains("auth")
        || k.contains("cert") || k.contains("cred")
}

fn json_has_redacted_val(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::String(s) => is_redacted_sentinel(s),
        serde_json::Value::Array(arr) => arr.iter().any(json_has_redacted_val),
        serde_json::Value::Object(obj) => obj.values().any(json_has_redacted_val),
        _ => false,
    }
}

/// Recursively detect redaction/vault sentinels inside JSON (including JSON Unicode escapes).
#[must_use]
pub fn config_json_contains_redacted_marker(raw: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(raw).map_or_else(
        |_| is_redacted_sentinel(raw),
        |v| json_has_redacted_val(&v),
    )
}

fn redact_value_recursive(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(obj) => {
            for (k, val) in obj.iter_mut() {
                if is_secret_config_key(k) {
                    let has_val = match val {
                        serde_json::Value::String(s) => !s.trim().is_empty(),
                        serde_json::Value::Null => false,
                        _ => true,
                    };
                    *val = serde_json::Value::String(if has_val { "[REDACTED]".to_owned() } else { String::new() });
                } else {
                    redact_value_recursive(val);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr { redact_value_recursive(item); }
        }
        _ => {}
    }
}

/// Redact all sensitive JSON keys recursively for safe API responses.
#[must_use]
pub fn redact_config_json_secrets(raw: &str) -> String {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return "{}".to_owned();
    };
    redact_value_recursive(&mut val);
    serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_owned())
}

fn value_has_nonempty_leaf(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::String(s) => !s.trim().is_empty(),
        serde_json::Value::Array(arr) => arr.iter().any(value_has_nonempty_leaf),
        serde_json::Value::Object(obj) => obj.values().any(value_has_nonempty_leaf),
        _ => true,
    }
}

fn seal_value_recursive(
    v: &mut serde_json::Value,
    prefix: &str,
    existing: &mut serde_json::Map<String, serde_json::Value>,
    changed: &mut bool,
) -> Result<(), StoreError> {
    match v {
        serde_json::Value::Object(obj) => {
            for (k, val) in obj.iter_mut() {
                let slot = if prefix.is_empty() { k.clone() } else { format!("{prefix}/{k}") };
                if is_secret_config_key(k) {
                    if matches!(val, serde_json::Value::Object(_) | serde_json::Value::Array(_)) {
                        if json_has_redacted_val(val) {
                            if existing.contains_key(&slot) {
                                *val = serde_json::Value::String("[VAULT]".to_owned());
                            } else {
                                return Err(StoreError::Integrity(format!(
                                    "refusing to persist redaction placeholder for unset secret field '{k}'"
                                )));
                            }
                        } else if value_has_nonempty_leaf(val) {
                            existing.insert(slot, val.clone());
                            *val = serde_json::Value::String("[VAULT]".to_owned());
                            *changed = true;
                        } else if existing.remove(&slot).is_some() {
                            *changed = true;
                        }
                    } else {
                        let scalar = match &*val {
                            serde_json::Value::String(s) => s.clone(),
                            serde_json::Value::Null => String::new(),
                            other => other.to_string(),
                        };
                        if is_redacted_sentinel(&scalar) {
                            if existing.contains_key(&slot) {
                                *val = serde_json::Value::String("[VAULT]".to_owned());
                            } else {
                                return Err(StoreError::Integrity(format!(
                                    "refusing to persist redaction placeholder for unset secret field '{k}'"
                                )));
                            }
                        } else if !scalar.trim().is_empty() {
                            existing.insert(slot, val.clone());
                            *val = serde_json::Value::String("[VAULT]".to_owned());
                            *changed = true;
                        } else if existing.remove(&slot).is_some() {
                            *changed = true;
                        }
                    }
                } else if matches!(val, serde_json::Value::Object(_) | serde_json::Value::Array(_)) {
                    seal_value_recursive(val, &slot, existing, changed)?;
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for (idx, item) in arr.iter_mut().enumerate() {
                let slot = format!("{prefix}[{idx}]");
                seal_value_recursive(item, &slot, existing, changed)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// True if a JSON payload contains any non-empty value under a secret-named key (including nested objects/arrays).
#[must_use]
pub fn config_json_has_nonempty_secret_key(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(obj) => obj.iter().any(|(k, val)| {
            if is_secret_config_key(k) {
                value_has_nonempty_leaf(val)
            } else if matches!(val, serde_json::Value::Object(_) | serde_json::Value::Array(_)) {
                config_json_has_nonempty_secret_key(val)
            } else {
                false
            }
        }),
        serde_json::Value::Array(arr) => arr.iter().any(config_json_has_nonempty_secret_key),
        _ => false,
    }
}

fn rehydrate_value_recursive(
    v: &mut serde_json::Value,
    prefix: &str,
    sec_map: &serde_json::Map<String, serde_json::Value>,
) {
    match v {
        serde_json::Value::Object(obj) => {
            for (k, val) in obj.iter_mut() {
                let slot = if prefix.is_empty() { k.clone() } else { format!("{prefix}/{k}") };
                if val.as_str() == Some("[VAULT]")
                    && let Some(real) = sec_map.get(&slot)
                {
                    *val = real.clone();
                } else {
                    rehydrate_value_recursive(val, &slot, sec_map);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for (idx, item) in arr.iter_mut().enumerate() {
                let slot = format!("{prefix}[{idx}]");
                rehydrate_value_recursive(item, &slot, sec_map);
            }
        }
        _ => {}
    }
}

/// Extract sensitive JSON keys recursively into the PQ vault and return a sanitized SQLite-safe JSON string.
pub fn seal_config_json_secrets_to_vault(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    raw_json: &str,
) -> Result<String, StoreError> {
    seal_config_json_secrets_to_vault_reset(vault_dir, company_id, slug, raw_json, false)
}

/// Validate JSON + seal sensitive keys into PQ vault, optionally clearing prior secrets atomically ONLY AFTER validation passes.
pub fn seal_config_json_secrets_to_vault_reset(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    raw_json: &str,
    reset_prior: bool,
) -> Result<String, StoreError> {
    let mut val = if raw_json.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        let parsed = serde_json::from_str::<serde_json::Value>(raw_json)
            .map_err(|e| StoreError::Integrity(format!("config JSON must be valid JSON: {e}")))?;
        if !parsed.is_object() && !parsed.is_array() {
            return Err(StoreError::Integrity("config JSON must be a JSON object or array".to_owned()));
        }
        parsed
    };
    ensure_vault_dir_0700(vault_dir)?;
    let _lock = acquire_vault_lock(vault_dir)?;
    let mut existing: serde_json::Map<String, serde_json::Value> = if reset_prior {
        serde_json::Map::new()
    } else if let Some(raw) = try_read_connector_secret_pq(vault_dir, company_id, slug)?.map(statera_pqc::Zeroizing::new) {
        serde_json::from_str(&raw).map_err(|e| StoreError::Io(format!("corrupt vaulted secret slot '{slug}': {e}")))?
    } else {
        serde_json::Map::new()
    };
    let mut changed = false;
    seal_value_recursive(&mut val, "", &mut existing, &mut changed)?;
    if changed || reset_prior {
        let payload = statera_pqc::Zeroizing::new(if existing.is_empty() { String::new() } else { serde_json::Value::Object(existing).to_string() });
        save_connector_secret_pq_locked(vault_dir, company_id, slug, &payload)?;
    }
    Ok(serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_owned()))
}

/// Rehydrate `[VAULT]` placeholders recursively from the PQ vault for internal live adapter calls.
pub fn rehydrate_config_json_secrets_from_vault(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    stored_json: &str,
) -> Result<String, StoreError> {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(stored_json) else {
        return Ok(stored_json.to_owned());
    };
    if let Some(raw_sec) = try_read_connector_secret_pq(vault_dir, company_id, slug)?.map(statera_pqc::Zeroizing::new) {
        let sec_map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&raw_sec)
            .map_err(|e| StoreError::Io(format!("corrupt vaulted secret slot '{slug}': {e}")))?;
        rehydrate_value_recursive(&mut val, "", &sec_map);
    }
    Ok(serde_json::to_string(&val).unwrap_or_else(|_| stored_json.to_owned()))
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
        // Config JSON rehydration must NEVER resurrect a vault secret when the stored JSON omits the key
        let sealed = seal_config_json_secrets_to_vault(&dir, 1, "fiscal_reg:k1", r#"{"api_secret":"top-secret-99","mode":"live"}"#).expect("seal cfg");
        assert!(sealed.contains("[VAULT]") && !sealed.contains("top-secret-99"));
        let rehyd_ok = rehydrate_config_json_secrets_from_vault(&dir, 1, "fiscal_reg:k1", &sealed).expect("rehyd ok");
        assert!(rehyd_ok.contains("top-secret-99"));
        let rehyd_omitted = rehydrate_config_json_secrets_from_vault(&dir, 1, "fiscal_reg:k1", r#"{"mode":"rebound"}"#).expect("rehyd omitted");
        assert!(!rehyd_omitted.contains("top-secret-99"), "omitted key must never resurrect sealed vault secret");
        // Corrupting the PQ vault MUST return Err (never silently wipe existing secrets!)
        fs::write(pq_vault_path(&dir), b"corrupt-bytes").expect("corrupt");
        assert!(save_connector_secret_pq(&dir, 1, "pay-stripe", "sk_live_x").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
