//! Complete Disaster-Recovery (DR) Backup & Restore Bundle (`statera.db` + external `ML-DSA-65`
//! audit key + Merkle anchor log + `vault/` `GoBD` documents & sealed connector secrets).
//!
//! Supports BOTH Web UI `.statera.pqenc` (`STPQ1\0` hybrid `ML-KEM-1024 + X25519 + AES-256-GCM`)
//! AND CLI `.age` (`age1pq1`) archives losslessly on `statera restore` and `POST /api/v3/backup/verify-roundtrip`.

use std::collections::HashSet;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use statera_pqc::{decrypt_backup_pq, load_pq_seal_keypair_readonly, open_bytes_pq, write_0600_atomic};
use statera_store::db::StateraDb;
use statera_store::vault_pq::verify_connector_vault_readable;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const MAX_DR_ENTRIES: usize = 10_000;

pub use super::dr_stage::{
    companion_audit_key_path, companion_merkle_log_path, make_private_dir_in,
    make_private_staging_dir_for_db, make_private_temp_dir, set_dir_0700,
};
use super::dr_stage::{
    acquire_restore_lock, backup_target_for_rollback, collect_vault_files, db_parent, db_stem,
    ensure_dir_non_symlink, ensure_regular_non_symlink, install_staged_file,
    restore_audit_key_target, restore_merkle_log_target, rollback_moved_targets, safe_rel_path,
    sqlite_wal_sidecars,
};

const STPQ_MAGIC: &[u8] = b"STPQ1\0";
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
const AGE_MAGIC: &[u8] = b"age-encryption.org/";
const MAX_DR_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupEnvelopeKind {
    Stpq1,
    AgePq1,
    Raw,
}

/// Pack a consistent SQLite snapshot + external audit signing key + Merkle anchor log + `vault/` files into a ZIP DR bundle.
pub fn build_dr_zip_bytes(
    db_path: &Path,
    snap_path: &Path,
    vault_dir: &Path,
    include_vault_unseal_key: bool,
) -> Result<(Vec<u8>, usize), String> {
    let mut cursor = Cursor::new(Vec::<u8>::new());
    let mut zip = ZipWriter::new(&mut cursor);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut count = 0_usize;

    let db_bytes = fs::read(snap_path).map_err(|e| format!("read snapshot: {e}"))?;
    zip.start_file("statera.db", opts).map_err(|e| e.to_string())?;
    zip.write_all(&db_bytes).map_err(|e| e.to_string())?;
    count += 1;

    let audit_key = companion_audit_key_path(db_path);
    let kb = statera_pqc::read_file_nofollow_0600(&audit_key, false)
        .map_err(|e| format!("refusing DR backup: audit signing key unreadable/symlink at {}: {e}", audit_key.display()))?;
    zip.start_file("audit.mldsa65.key", opts).map_err(|e| e.to_string())?;
    zip.write_all(&kb).map_err(|e| e.to_string())?;
    count += 1;

    let merkle_log = companion_merkle_log_path(db_path);
    match statera_pqc::read_file_nofollow_0600(&merkle_log, false) {
        Ok(mb) => {
            zip.start_file("merkle-anchors.jsonl", opts).map_err(|e| e.to_string())?;
            zip.write_all(&mb).map_err(|e| e.to_string())?;
            count += 1;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("refusing DR backup: merkle log unreadable/symlink at {}: {e}", merkle_log.display())),
    }

    match fs::symlink_metadata(vault_dir) {
        Ok(m) if m.file_type().is_symlink() => return Err(format!("refusing DR backup: symlink detected at vault dir {}", vault_dir.display())),
        Ok(m) if m.file_type().is_dir() => {
            let mut vault_files = Vec::new();
            collect_vault_files(vault_dir, vault_dir, include_vault_unseal_key, &mut vault_files)?;
            vault_files.sort_by(|a, b| a.0.cmp(&b.0));
            for (arc_name, disk_path) in vault_files {
                let fb = statera_pqc::read_file_nofollow_0600(&disk_path, false)
                    .map_err(|e| format!("read vault file {} (O_NOFOLLOW): {e}", disk_path.display()))?;
                zip.start_file(&arc_name, opts).map_err(|e| e.to_string())?;
                zip.write_all(&fb).map_err(|e| e.to_string())?;
                count += 1;
            }
        }
        Ok(_) => return Err(format!("refusing DR backup: non-directory vault at {}", vault_dir.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("stat vault dir {}: {e}", vault_dir.display())),
    }

    zip.finish().map_err(|e| e.to_string())?;
    Ok((cursor.into_inner(), count))
}

/// Unseal any Statera backup format (encrypted DR envelope, `.age` archive, or plaintext) using read-only
/// key loading and a private `0700` staging directory beside the input file (avoids 64 MiB `/tmp` limit).
pub fn unseal_backup_bytes(
    input_path: &Path,
    identity_path: &Path,
) -> Result<(Vec<u8>, BackupEnvelopeKind), String> {
    let raw = fs::read(input_path).map_err(|e| format!("read backup {}: {e}", input_path.display()))?;
    if raw.starts_with(STPQ_MAGIC) {
        let kp = load_pq_seal_keypair_readonly(identity_path)
            .map_err(|e| format!("read backup unseal key {}: {e}", identity_path.display()))?;
        let plain = open_bytes_pq(&kp, "statera-backup-v1", &raw)
            .map_err(|e| format!("unseal STPQ1 backup failed: {e}"))?;
        return Ok((plain, BackupEnvelopeKind::Stpq1));
    }
    if raw.starts_with(AGE_MAGIC) {
        let tmp_dir = make_private_staging_dir_for_db(input_path, ".statera-age-dec")
            .or_else(|_| make_private_temp_dir("statera-age-dec"))?;
        let tmp = tmp_dir.join("decrypted.bin");
        let dec = decrypt_backup_pq(identity_path, input_path, &tmp);
        let bytes = dec
            .map_err(|e| format!("age decrypt failed: {e}"))
            .and_then(|()| fs::read(&tmp).map_err(|e| format!("read decrypted backup: {e}")));
        let _ = fs::remove_dir_all(&tmp_dir);
        return bytes.map(|b| (b, BackupEnvelopeKind::AgePq1));
    }
    if raw.starts_with(ZIP_MAGIC) || raw.starts_with(SQLITE_MAGIC) {
        return Ok((raw, BackupEnvelopeKind::Raw));
    }
    Err("unrecognized backup format (expected encrypted backup envelope, .age archive, DR ZIP, or SQLite)".to_owned())
}

enum StagedEntry {
    Db(Vec<u8>),
    AuditKey(Vec<u8>),
    MerkleLog(Vec<u8>),
    VaultFile(PathBuf, Vec<u8>),
}

/// True two-phase atomic DR restore:
/// 1) validates every ZIP entry (zero duplicates, allowlisted paths, 512 MiB cap),
/// 2) writes the full bundle into a sibling `0700` staging directory & runs `verify_restored_dr_integrity`
///    against the staged copy BEFORE touching any live target,
/// 3) moves existing live targets into a sibling `0700` rollback directory, swaps staged targets into place,
///    and automatically restores every live target if any swap step fails.
pub fn restore_dr_bytes(
    raw: &[u8],
    out_db: &Path,
    stpq_identity_for_vault: Option<&Path>,
    respect_env_key_targets: bool,
) -> Result<usize, String> {
    let parent = db_parent(out_db);
    fs::create_dir_all(&parent).map_err(|e| format!("create output dir: {e}"))?;

    if raw.starts_with(SQLITE_MAGIC) {
        let stage = make_private_staging_dir_for_db(out_db, ".statera-restore-stage")?;
        let staged_db = stage.join("statera.db");
        let res = (|| -> Result<usize, String> {
            write_0600_atomic(&staged_db, raw).map_err(|e| format!("stage sqlite db: {e}"))?;
            let audit_target = if respect_env_key_targets { companion_audit_key_path(out_db) } else { restore_audit_key_target(out_db) };
            if !ensure_regular_non_symlink(&audit_target, "audit signing key")? {
                return Err(format!("staged sqlite db requires external audit signing key at {} before cutover", audit_target.display()));
            }
            let db = StateraDb::open_with_key_path(&staged_db, Some(audit_target), None)
                .map_err(|e| format!("staged sqlite db failed open check: {e}"))?;
            let ver = db.verify_all().map_err(|e| format!("staged sqlite db verify_all failed: {e}"))?;
            if !ver.ok { return Err(format!("staged sqlite db failed integrity verification: {}", ver.issues.join("; "))); }
            db.verify_active_audit_key_matches_db().map_err(|e| format!("staged sqlite db audit key verification failed: {e}"))?;
            let live_vault = parent.join("vault");
            if ensure_dir_non_symlink(&live_vault, "target vault dir")? {
                let _ = ensure_regular_non_symlink(&live_vault.join("vault_unseal.pqkey"), "target vault unseal key")?;
            }
            verify_connector_vault_readable(&live_vault).map_err(|e| format!("target connector vault readability check failed before cutover: {e}"))?;
            db.checkpoint_wal_truncate().map_err(|e| format!("staged sqlite WAL checkpoint failed before cutover: {e}"))?;
            drop(db);
            let (s_wal, s_shm) = sqlite_wal_sidecars(&staged_db);
            let _ = fs::remove_file(&s_wal);
            let _ = fs::remove_file(&s_shm);
            let _lock = acquire_restore_lock(out_db)?;
            let rb = make_private_staging_dir_for_db(out_db, ".statera-restore-rb")?;
            let mut moved = Vec::new();
            let mut db_installed = false;
            let (wal, shm) = sqlite_wal_sidecars(out_db);
            let merkle_target = if respect_env_key_targets { companion_merkle_log_path(out_db) } else { restore_merkle_log_target(out_db) };
            let swap = (|| -> Result<(), String> {
                backup_target_for_rollback(out_db, &rb, "statera.db", &mut moved)?;
                backup_target_for_rollback(&wal, &rb, "statera.db-wal", &mut moved)?;
                backup_target_for_rollback(&shm, &rb, "statera.db-shm", &mut moved)?;
                if fs::symlink_metadata(&merkle_target).is_ok() {
                    backup_target_for_rollback(&merkle_target, &rb, "merkle-anchors.jsonl", &mut moved)?;
                }
                db_installed = true;
                install_staged_file(&staged_db, out_db)?;
                verify_restored_dr_integrity(out_db, respect_env_key_targets)?;
                Ok(())
            })();
            if let Err(e) = swap {
                if db_installed {
                    let _ = fs::remove_file(out_db);
                    let _ = fs::remove_file(&wal);
                    let _ = fs::remove_file(&shm);
                }
                match rollback_moved_targets(&moved) {
                    Ok(()) => {
                        let _ = fs::remove_dir_all(&rb);
                        return Err(e);
                    }
                    Err(rb_errs) => {
                        eprintln!("[statera][DR_ROLLBACK_ALERT] preserving rollback directory {} after incomplete rollback", rb.display());
                        return Err(format!("{e}; ROLLBACK INCOMPLETE (preserved rollback dir {}): {}", rb.display(), rb_errs.join("; ")));
                    }
                }
            }
            let _ = fs::remove_dir_all(&rb);
            Ok(1)
        })();
        let _ = fs::remove_dir_all(&stage);
        return res;
    }
    if !raw.starts_with(ZIP_MAGIC) {
        return Err("decrypted backup payload is neither a Statera DR ZIP nor a SQLite database".to_owned());
    }

    // Phase 1: Complete archive read + duplicate/path/cap validation in memory.
    let mut archive = ZipArchive::new(Cursor::new(raw)).map_err(|e| format!("open DR zip: {e}"))?;
    if archive.len() > MAX_DR_ENTRIES {
        return Err(format!("DR archive exceeds maximum allowed entry count ({MAX_DR_ENTRIES})"));
    }
    let mut seen_names = HashSet::new();
    let mut staged = Vec::new();
    let mut saw_db = false;
    let mut saw_audit_key = false;
    let mut saw_merkle = false;
    let mut saw_pq_vault = false;
    let mut saw_vault_key = false;
    let mut saw_vault_any = false;
    let mut total_uncompressed = 0_u64;

    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(|e| format!("zip entry: {e}"))?;
        if entry.is_symlink() {
            return Err("rejected symlink entry in DR archive".to_owned());
        }
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| format!("zip entry name: {e}"))?.into_owned();
        let canonical_key = if let Some(rel_raw) = name.strip_prefix("vault/") {
            let Some(rel) = safe_rel_path(rel_raw) else {
                return Err(format!("rejected unsafe DR archive path: {name}"));
            };
            format!("vault/{}", rel.display())
        } else {
            name.clone()
        };
        if !seen_names.insert(canonical_key) {
            return Err(format!("rejected duplicate entry in DR archive: {name}"));
        }
        let cap_rem = MAX_DR_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        let mut buf = Vec::new();
        entry
            .take(cap_rem.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| format!("read zip entry {name}: {e}"))?;
        total_uncompressed = total_uncompressed.saturating_add(u64::try_from(buf.len()).unwrap_or(u64::MAX));
        if total_uncompressed > MAX_DR_UNCOMPRESSED_BYTES {
            return Err("DR archive exceeds maximum allowed decompressed size (512 MiB)".to_owned());
        }
        if name == "statera.db" {
            if !buf.starts_with(SQLITE_MAGIC) {
                return Err("DR archive statera.db header is not valid SQLite".to_owned());
            }
            saw_db = true;
            staged.push(StagedEntry::Db(buf));
        } else if name == "audit.mldsa65.key" {
            saw_audit_key = true;
            staged.push(StagedEntry::AuditKey(buf));
        } else if name == "merkle-anchors.jsonl" {
            saw_merkle = true;
            staged.push(StagedEntry::MerkleLog(buf));
        } else if let Some(rel_raw) = name.strip_prefix("vault/") {
            let Some(rel) = safe_rel_path(rel_raw) else {
                return Err(format!("rejected unsafe DR archive path: {name}"));
            };
            saw_vault_any = true;
            if rel == Path::new("connector_secrets.pqvault") {
                saw_pq_vault = true;
            }
            if rel == Path::new("vault_unseal.pqkey") {
                saw_vault_key = true;
            }
            staged.push(StagedEntry::VaultFile(rel, buf));
        } else {
            return Err(format!("rejected unexpected entry in DR archive: {name}"));
        }
    }
    if !saw_db {
        return Err("DR backup archive is missing statera.db".to_owned());
    }
    let restored = staged.len();

    // Phase 2: Materialize entire restore into a private 0700 sibling staging directory & verify BEFORE swap.
    let stage_dir = make_private_staging_dir_for_db(out_db, ".statera-restore-stage")?;
    let staged_db = stage_dir.join(format!("{}.db", db_stem(out_db)));
    let staged_audit = restore_audit_key_target(&staged_db);
    let staged_merkle = restore_merkle_log_target(&staged_db);
    let staged_vault = stage_dir.join("vault");

    let run = (|| -> Result<usize, String> {
        for item in staged {
            match item {
                StagedEntry::Db(buf) => {
                    write_0600_atomic(&staged_db, &buf).map_err(|e| format!("stage db: {e}"))?;
                }
                StagedEntry::AuditKey(buf) => {
                    write_0600_atomic(&staged_audit, &buf).map_err(|e| format!("stage audit key: {e}"))?;
                }
                StagedEntry::MerkleLog(buf) => {
                    write_0600_atomic(&staged_merkle, &buf).map_err(|e| format!("stage merkle log: {e}"))?;
                }
                StagedEntry::VaultFile(rel, buf) => {
                    let target = staged_vault.join(rel);
                    if let Some(p) = target.parent() {
                        fs::create_dir_all(p).map_err(|e| format!("stage vault subdir: {e}"))?;
                    }
                    write_0600_atomic(&target, &buf).map_err(|e| format!("stage vault file: {e}"))?;
                }
            }
        }
        if saw_vault_any && !saw_vault_key {
            let live_vault = parent.join("vault");
            let live_vault_key = live_vault.join("vault_unseal.pqkey");
            let source_key = if let Some(p) = stpq_identity_for_vault
                && ensure_regular_non_symlink(p, "recovery identity key")?
            {
                Some(p)
            } else if ensure_dir_non_symlink(&live_vault, "live vault dir")?
                && ensure_regular_non_symlink(&live_vault_key, "live vault unseal key")?
            {
                Some(live_vault_key.as_path())
            } else {
                None
            };
            if let Some(key_src) = source_key {
                let key_bytes = statera_pqc::read_file_nofollow_0600(key_src, true)
                    .map_err(|e| format!("read recovery identity key for vault restore: {e}"))?;
                fs::create_dir_all(&staged_vault).map_err(|e| format!("stage vault dir: {e}"))?;
                set_dir_0700(&staged_vault)?;
                write_0600_atomic(&staged_vault.join("vault_unseal.pqkey"), &key_bytes)
                    .map_err(|e| format!("stage vault unseal key: {e}"))?;
            }
        }
        let _ = saw_pq_vault;
        if staged_vault.is_dir() {
            set_dir_0700(&staged_vault)?;
        }

        // Pre-swap cryptographic verification on the staged tree (live targets remain 100% untouched if this fails!).
        verify_restored_dr_integrity(&staged_db, false)?;
        // Checkpoint staged WAL strictly via explicit key path (never env-respecting open, never swallowing errors).
        let staged_key_for_ckpt = staged_audit.is_file().then(|| staged_audit.clone());
        let staged_db_conn = StateraDb::open_with_key_path(&staged_db, staged_key_for_ckpt, None)
            .map_err(|e| format!("reopen staged db for WAL checkpoint: {e}"))?;
        staged_db_conn
            .checkpoint_wal_truncate()
            .map_err(|e| format!("staged WAL checkpoint failed before atomic swap: {e}"))?;
        drop(staged_db_conn);
        let (s_wal, s_shm) = sqlite_wal_sidecars(&staged_db);
        let _ = fs::remove_file(&s_wal);
        let _ = fs::remove_file(&s_shm);

        // Phase 3: Exclusive lock + atomic live swap with post-swap verification BEFORE releasing rollback backup.
        let _lock = acquire_restore_lock(out_db)?;
        let vault_target = parent.join("vault");
        let audit_target = if respect_env_key_targets {
            companion_audit_key_path(out_db)
        } else {
            restore_audit_key_target(out_db)
        };
        let merkle_target = if respect_env_key_targets {
            companion_merkle_log_path(out_db)
        } else {
            restore_merkle_log_target(out_db)
        };
        let rb_dir = make_private_staging_dir_for_db(out_db, ".statera-restore-rb")?;
        let mut moved = Vec::new();
        let mut created: Vec<PathBuf> = Vec::new();
        let (wal, shm) = sqlite_wal_sidecars(out_db);
        let swap = (|| -> Result<(), String> {
            backup_target_for_rollback(out_db, &rb_dir, "statera.db", &mut moved)?;
            backup_target_for_rollback(&wal, &rb_dir, "statera.db-wal", &mut moved)?;
            backup_target_for_rollback(&shm, &rb_dir, "statera.db-shm", &mut moved)?;
            if saw_audit_key {
                backup_target_for_rollback(&audit_target, &rb_dir, "audit.mldsa65.key", &mut moved)?;
            }
            if saw_merkle || fs::symlink_metadata(&merkle_target).is_ok() {
                backup_target_for_rollback(&merkle_target, &rb_dir, "merkle-anchors.jsonl", &mut moved)?;
            }
            if saw_vault_any || fs::symlink_metadata(&vault_target).is_ok() {
                backup_target_for_rollback(&vault_target, &rb_dir, "vault", &mut moved)?;
            }
            install_staged_file(&staged_db, out_db)?;
            created.push(out_db.to_path_buf());
            if saw_audit_key {
                install_staged_file(&staged_audit, &audit_target)?;
                created.push(audit_target.clone());
            }
            if saw_merkle {
                install_staged_file(&staged_merkle, &merkle_target)?;
                created.push(merkle_target.clone());
            }
            if saw_vault_any {
                fs::rename(&staged_vault, &vault_target)
                    .map_err(|e| format!("atomic swap vault dir: {e}"))?;
                created.push(vault_target.clone());
            }
            // Verify live targets BEFORE discarding rollback directory!
            verify_restored_dr_integrity(out_db, respect_env_key_targets)?;
            Ok(())
        })();
        if let Err(e) = swap {
            for p in created.iter().rev() {
                if let Ok(m) = fs::symlink_metadata(p) {
                    if m.file_type().is_dir() {
                        let _ = fs::remove_dir_all(p);
                    } else {
                        let _ = fs::remove_file(p);
                    }
                }
            }
            if created.iter().any(|p| p == out_db) {
                let _ = fs::remove_file(&wal);
                let _ = fs::remove_file(&shm);
            }
            match rollback_moved_targets(&moved) {
                Ok(()) => {
                    let _ = fs::remove_dir_all(&rb_dir);
                    return Err(e);
                }
                Err(rb_errs) => {
                    eprintln!("[statera][DR_ROLLBACK_ALERT] preserving rollback directory {} after incomplete rollback", rb_dir.display());
                    return Err(format!("{e}; ROLLBACK INCOMPLETE (preserved rollback dir {}): {}", rb_dir.display(), rb_errs.join("; ")));
                }
            }
        }
        let _ = fs::remove_dir_all(&rb_dir);
        Ok(restored)
    })();
    let _ = fs::remove_dir_all(&stage_dir);
    run
}

/// End-to-end cryptographic verification of a restored DR directory:
/// 1) `verify_all().ok` (ledger + audit chain + security profile),
/// 2) external signing key matches `audit_keys.public_key_hex` in DB,
/// 3) encrypted connector secrets vault (if present) decrypts cleanly with the vault unseal key.
pub fn verify_restored_dr_integrity(
    out_db: &Path,
    respect_env_key_targets: bool,
) -> Result<(u64, usize), String> {
    let reopened = if respect_env_key_targets {
        StateraDb::open(out_db)
    } else {
        StateraDb::open_with_key_path(
            out_db,
            Some(restore_audit_key_target(out_db)),
            Some(restore_merkle_log_target(out_db)),
        )
    }
    .map_err(|e| format!("open restored db: {e}"))?;
    let rep = reopened.verify_all().map_err(|e| format!("verify_all: {e}"))?;
    if !rep.ok {
        return Err(format!("restored backup failed verify_all: {:?}", rep.issues));
    }
    reopened
        .verify_active_audit_key_matches_db()
        .map_err(|e| e.to_string())?;
    let vault_dir = db_parent(out_db).join("vault");
    let secrets = verify_connector_vault_readable(&vault_dir).map_err(|e| e.to_string())?;
    Ok((rep.audit_entries_verified, secrets))
}
