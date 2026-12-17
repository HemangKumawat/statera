//! Single-writer `SQLite` WAL persistence with external `0600` `ML-DSA-65` signing keys,
//! HGB § 290/§ 311 multi-entity governance, and self-verifying `GoBD` audit chain.

mod companies;
pub(crate) mod ledger;
mod stock;
mod verify;

pub use ledger::ChartAccounts;

use std::path::{Path, PathBuf};

use std::sync::{Arc, Mutex};

use chrono::Utc;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::idempotency::ApplyOutcome;
use statera_core::inventory::StockError;
use statera_core::ledger::PostError;
use statera_core::security::{ConsolidationMode, CryptoProfile};
use statera_core::CompanyId;
use statera_pqc::{
    AuditKeypair, PqcError, append_external_merkle_anchor, generate_ml_dsa_65_keypair,
    load_audit_keypair_file, save_audit_keypair_0600, sign_audit_entry,
};
use thiserror::Error;

use crate::german::clean_room_de_skr03_accounts;
use crate::schema;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("ledger rule rejected posting: {0}")]
    Ledger(#[from] PostError),
    #[error("inventory rule rejected move: {0}")]
    Stock(#[from] StockError),
    #[error("post-quantum crypto error: {0}")]
    Pqc(#[from] PqcError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("integrity failure: {0}")]
    Integrity(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("integer conversion error")]
    IntConv,
}

pub(crate) fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

pub(crate) fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyRow {
    pub id: u64,
    pub name: String,
    pub country: String,
    pub preset: String,
    pub legal_form: String,
    pub vat_id: String,
    pub iban: String,
    pub city: String,
    pub consolidation_mode: ConsolidationMode,
    pub ownership_bps: u32,
    #[serde(default)] pub street: String,
    #[serde(default)] pub postal_code: String,
    #[serde(default)] pub phone: String,
    #[serde(default)] pub email: String,
    #[serde(default)] pub hrb_ref: String,
    #[serde(default)] pub managing_director: String,
    #[serde(default)] pub registry_court: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialBalanceRow {
    pub account_id: u64,
    pub code: u64,
    pub name: String,
    pub debit_minor: u64,
    pub credit_minor: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "verification report exposes distinct independent compliance flags"
)]
pub struct VerificationReport {
    pub ok: bool,
    pub company_count: u64,
    pub posted_moves_checked: u64,
    pub total_debit_minor: u128,
    pub total_credit_minor: u128,
    pub audit_entries_verified: u64,
    pub stock_quants_checked: u64,
    pub pqc_profile: CryptoProfile,
    pub pqc_admitted: bool,
    pub audit_private_key_external: bool,
    pub age_pq_binary_available: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostResult {
    pub outcome: ApplyOutcome,
    pub move_id: Option<u64>,
    pub audit_seq: Option<u64>,
}

type PendingAnchors = Arc<Mutex<Vec<(u64, String, String, String)>>>;

/// Snapshot of the external `ML-DSA-65` signing keypair used inside `SQLite` transactions.
#[derive(Clone)]
pub struct AuditSigner {
    pub key_id: String,
    pub keypair: AuditKeypair,
    pub anchor_path: Option<PathBuf>,
    pub(crate) pending_anchors: PendingAnchors,
}

impl std::fmt::Debug for AuditSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditSigner")
            .field("key_id", &self.key_id)
            .field("keypair", &self.keypair)
            .finish_non_exhaustive()
    }
}

impl AuditSigner {
    pub(crate) fn append_tx(
        &self,
        tx: &rusqlite::Connection,
        event_type: &str,
        payload: &[u8],
    ) -> Result<u64, StoreError> {
        let tip: Option<(i64, String)> = tx
            .query_row(
                "SELECT seq, entry_hash_hex FROM audit_chain ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (next_seq, prev_hash) = match tip {
            Some((s, h)) => (to_u64(s)? + 1, h),
            None => (0, "0".repeat(64)),
        };
        let entry = sign_audit_entry(&self.keypair, next_seq, &prev_hash, payload)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO audit_chain
             (seq, key_id, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex, event_type, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'ml_dsa_65', ?6, ?7, ?8)",
            params![
                to_i64(entry.seq)?,
                self.key_id,
                entry.prev_hash_hex,
                entry.payload_hash_hex,
                entry.entry_hash_hex,
                entry.signature_hex,
                event_type,
                now
            ],
        )?;
        if self.anchor_path.is_some()
            && let Ok(mut buf) = self.pending_anchors.lock()
        {
            buf.push((entry.seq, entry.entry_hash_hex, self.keypair.public_key_hex.clone(), now));
        }
        Ok(entry.seq)
    }
}

pub struct StateraDb {
    pub(crate) conn: Connection,
    key_path: Option<PathBuf>,
    anchor_path: Option<PathBuf>,
    active_key: Option<(String, AuditKeypair)>,
    pending_anchors: PendingAnchors,
}

impl Drop for StateraDb {
    fn drop(&mut self) {
        self.flush_committed_anchors();
    }
}

impl std::fmt::Debug for StateraDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StateraDb")
            .field("has_active_key", &self.active_key.is_some())
            .finish_non_exhaustive()
    }
}

fn default_external_key_path(db_path: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("STATERA_AUDIT_KEY_FILE")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    let stem = db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("statera");
    let parent = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join(format!(".{stem}.mldsa65.key"))
}

fn default_merkle_anchor_path(db_path: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("STATERA_MERKLE_ANCHOR_FILE")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    let stem = db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("statera");
    let parent = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join(format!(".{stem}.merkle-anchors.jsonl"))
}

impl StateraDb {
    pub(crate) fn conn_ref(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let key_path = default_external_key_path(path);
        let anchor_path = default_merkle_anchor_path(path);
        Self::open_with_key_path(path, Some(key_path), Some(anchor_path))
    }

    pub fn open_with_key_path(
        path: &Path,
        key_path: Option<PathBuf>,
        anchor_path: Option<PathBuf>,
    ) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        schema::migrate_all(&conn, key_path.as_deref())?;
        let active_key = match key_path.as_deref() {
            Some(p) if p.is_file() => Some(load_audit_keypair_file(p)?),
            _ => None,
        };
        Ok(Self {
            conn,
            key_path,
            anchor_path,
            active_key,
            pending_anchors: Arc::new(Mutex::new(Vec::new())),
        })
    }

    /// Open a persistent read-only WAL connection (zero DDL, used by `DbPool` readers).
    pub(crate) fn open_readonly(path: &Path) -> Result<Self, StoreError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch("PRAGMA busy_timeout = 5000; PRAGMA query_only = ON;")?;
        Ok(Self {
            conn,
            key_path: None,
            anchor_path: None,
            active_key: None,
            pending_anchors: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        schema::migrate_all(&conn, None)?;
        Ok(Self {
            conn,
            key_path: None,
            anchor_path: None,
            active_key: None,
            pending_anchors: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub(crate) fn audit_signer(&self) -> Result<AuditSigner, StoreError> {
        let (key_id, keypair) = self.active_key.as_ref().ok_or_else(|| {
            StoreError::NotFound(
                "external ML-DSA-65 audit signing key not loaded (run init or configure STATERA_AUDIT_KEY_FILE)"
                    .to_owned(),
            )
        })?;
        Ok(AuditSigner {
            key_id: key_id.clone(),
            keypair: keypair.clone(),
            anchor_path: self.anchor_path.clone(),
            pending_anchors: Arc::clone(&self.pending_anchors),
        })
    }

    /// Flush buffered external Merkle anchors strictly AFTER SQLite commits, verifying each
    /// `(seq, entry_hash_hex)` is durably present in `audit_chain` (zero phantom anchors on rollback).
    pub fn flush_committed_anchors(&self) {
        if !self.conn.is_autocommit() { return; }
        let Some(ap) = &self.anchor_path else { return; };
        let pending = match self.pending_anchors.lock() {
            Ok(mut buf) => std::mem::take(&mut *buf),
            Err(_) => return,
        };
        for (seq, hash, pk, ts) in pending {
            let committed = to_i64(seq).ok().and_then(|s| {
                self.conn.query_row(
                    "SELECT 1 FROM audit_chain WHERE seq = ?1 AND entry_hash_hex = ?2",
                    params![s, hash],
                    |_| Ok(()),
                ).optional().ok().flatten()
            }).is_some();
            if committed
                && let Err(e) = append_external_merkle_anchor(ap, seq, &hash, &pk, &ts)
            {
                eprintln!("[statera][AUDIT_ANCHOR_ERR] failed to append external Merkle anchor seq={seq}: {e}");
            }
        }
    }

    /// Execute `f` atomically: starts `BEGIN IMMEDIATE` when autocommit, or a nested `SAVEPOINT` otherwise.
    pub fn run_atomic_tx<T, F: FnOnce(&mut Self) -> Result<T, StoreError>>(
        &mut self,
        name: &str,
        f: F,
    ) -> Result<T, StoreError> {
        let outer = self.conn.is_autocommit();
        if outer {
            self.conn.execute_batch("BEGIN IMMEDIATE")?;
        } else {
            self.conn.execute_batch(&format!("SAVEPOINT {name}"))?;
        }
        match f(self) {
            Ok(v) => {
                if outer {
                    self.conn.execute_batch("COMMIT")?;
                    self.flush_committed_anchors();
                } else {
                    self.conn.execute_batch(&format!("RELEASE SAVEPOINT {name}"))?;
                }
                Ok(v)
            }
            Err(e) => {
                if outer {
                    let _ = self.conn.execute_batch("ROLLBACK");
                    if let Ok(mut buf) = self.pending_anchors.lock() { buf.clear(); }
                } else {
                    let _ = self.conn.execute_batch(&format!("ROLLBACK TO SAVEPOINT {name}; RELEASE SAVEPOINT {name}"));
                }
                Err(e)
            }
        }
    }

    /// Initialize primary company (`id = 1`) with SKR03 accounts and an external `0600` `ML-DSA-65` key.
    pub fn init_company(
        &mut self,
        name: &str,
        country: &str,
        preset: &str,
        vat_id: &str,
    ) -> Result<(CompanyId, String), StoreError> {
        let now = Utc::now().to_rfc3339();
        let existing_key: Option<String> = self
            .conn
            .query_row("SELECT key_id FROM audit_keys LIMIT 1", [], |r| r.get(0))
            .optional()?;
        let new_kp = if existing_key.is_none() {
            let kp = generate_ml_dsa_65_keypair()?;
            let kid = format!("mldsa65-{}", &kp.public_key_hex[..16]);
            if let Some(kp_path) = &self.key_path {
                save_audit_keypair_0600(kp_path, &kid, &kp)?;
            }
            Some((kid, kp))
        } else {
            None
        };

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO companies (id, name, country, preset, vat_id, created_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![name, country, preset, vat_id, now],
        )?;
        for acc in clean_room_de_skr03_accounts() {
            let code_i = to_i64(acc.code)?;
            let parent_i = acc.parent_code.map(to_i64).transpose()?;
            tx.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5)",
                params![code_i, parent_i, acc.name_en, acc.name_de, acc.kind],
            )?;
        }
        let active_key_id = if let Some(k) = existing_key {
            k
        } else if let Some((kid, kp)) = new_kp {
            tx.execute(
                "INSERT INTO audit_keys (key_id, alg, public_key_hex, created_at)
                 VALUES (?1, 'ml_dsa_65', ?2, ?3)",
                params![kid, kp.public_key_hex, now],
            )?;
            let genesis_payload = format!("company.init|id=1|name={name}|country={country}");
            let entry = sign_audit_entry(&kp, 0, &"0".repeat(64), genesis_payload.as_bytes())?;
            tx.execute(
                "INSERT INTO audit_chain
                 (seq, key_id, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex, event_type, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'ml_dsa_65', ?6, 'company.init', ?7)",
                params![
                    to_i64(entry.seq)?,
                    kid,
                    entry.prev_hash_hex,
                    entry.payload_hash_hex,
                    entry.entry_hash_hex,
                    entry.signature_hex,
                    now
                ],
            )?;
            if self.anchor_path.is_some()
                && let Ok(mut buf) = self.pending_anchors.lock()
            {
                buf.push((entry.seq, entry.entry_hash_hex, kp.public_key_hex.clone(), now));
            }
            self.active_key = Some((kid.clone(), kp));
            kid
        } else {
            return Err(StoreError::Integrity("audit key init invariant violated".to_owned()));
        };
        tx.commit()?;
        self.flush_committed_anchors();
        let existing_mod_rows: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM company_modules WHERE company_id = 1", [], |r| r.get(0))
            .unwrap_or(0);
        if existing_mod_rows == 0 {
            let starter_profile = match preset.trim().to_ascii_lowercase().as_str() {
                "hospitality" | "hospitality_de" | "hospitality-de" | "hospitality-starter" => {
                    Some("hospitality-starter")
                }
                "ngo_skr42" | "de_skr42" | "ngo-verein-de" => Some("ngo-verein-de"),
                "uni_drittmittel" | "de_uni_drittmittel" | "university-lab-de" => {
                    Some("university-lab-de")
                }
                "minimal" | "minimal-books" => Some("minimal-books"),
                _ => None,
            };
            if let Some(slug) = starter_profile {
                let _ = self.apply_vertical_profile(1, slug)?;
            }
        }
        Ok((1, active_key_id))
    }

    pub fn active_audit_keypair(&self) -> Result<AuditKeypair, StoreError> {
        Ok(self.audit_signer()?.keypair)
    }

    /// Take an online consistent `SQLite` snapshot to `dest_path` (`VACUUM INTO`, ONCE-safe).
    pub fn snapshot_consistent(&self, dest_path: &Path) -> Result<(), StoreError> {
        if dest_path.exists() {
            std::fs::remove_file(dest_path)
                .map_err(|e| StoreError::Integrity(format!("remove old snapshot: {e}")))?;
        }
        let escaped = dest_path.to_string_lossy().replace('\'', "''");
        self.conn.execute(&format!("VACUUM INTO '{escaped}'"), [])?;
        Ok(())
    }
}
