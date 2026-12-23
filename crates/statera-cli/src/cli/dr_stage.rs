//! Private `0700` staging, rollback, and vault-walk helpers for `dr_bundle`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use statera_pqc::{random_token_hex, write_0600_atomic};

pub fn db_stem(db_path: &Path) -> String {
    db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("statera")
        .to_owned()
}

pub fn db_parent(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

pub fn companion_audit_key_path(db_path: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("STATERA_AUDIT_KEY_FILE")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    restore_audit_key_target(db_path)
}

pub fn companion_merkle_log_path(db_path: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("STATERA_MERKLE_ANCHOR_FILE")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    restore_merkle_log_target(db_path)
}

pub fn restore_audit_key_target(out_db: &Path) -> PathBuf {
    db_parent(out_db).join(format!(".{}.mldsa65.key", db_stem(out_db)))
}

pub fn restore_merkle_log_target(out_db: &Path) -> PathBuf {
    db_parent(out_db).join(format!(".{}.merkle-anchors.jsonl", db_stem(out_db)))
}

pub fn set_dir_0700(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
        let dir_f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(path)
            .map_err(|e| format!("open dir O_NOFOLLOW {}: {e}", path.display()))?;
        dir_f
            .set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("fchmod 0700 {}: {e}", path.display()))?;
        let mode = dir_f.metadata().map_err(|e| format!("fstat {}: {e}", path.display()))?.mode() & 0o777;
        if mode != 0o700 {
            return Err(format!("refusing directory {} with mode {mode:o} (expected 0700)", path.display()));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Atomically create a brand-new `0700` directory with CSPRNG suffix (non-recursive; zero TOCTOU race).
pub fn make_private_dir_in(base: &Path, prefix: &str) -> Result<PathBuf, String> {
    if !base.exists() {
        fs::create_dir_all(base).map_err(|e| format!("create base dir {}: {e}", base.display()))?;
    }
    let nonce = random_token_hex(12).map_err(|e| format!("CSPRNG nonce: {e}"))?;
    let dir = base.join(format!("{prefix}-{nonce}"));
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        b.mode(0o700);
    }
    b.create(&dir)
        .map_err(|e| format!("create private 0700 dir {}: {e}", dir.display()))?;
    set_dir_0700(&dir)?;
    Ok(dir)
}

/// Create a private `0700` staging directory beside `db_path` (stays on persistent `/storage` off 64 MiB `/tmp`
/// and guarantees same-filesystem atomic rename).
pub fn make_private_staging_dir_for_db(db_path: &Path, prefix: &str) -> Result<PathBuf, String> {
    make_private_dir_in(&db_parent(db_path), prefix)
}

pub fn make_private_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let base = std::env::var_os("STATERA_TMPDIR")
        .filter(|v| !v.is_empty())
        .map_or_else(std::env::temp_dir, PathBuf::from);
    make_private_dir_in(&base, prefix)
}

pub fn sqlite_wal_sidecars(db_path: &Path) -> (PathBuf, PathBuf) {
    let mut wal = db_path.as_os_str().to_os_string();
    wal.push("-wal");
    let mut shm = db_path.as_os_str().to_os_string();
    shm.push("-shm");
    (PathBuf::from(wal), PathBuf::from(shm))
}

pub fn collect_vault_files(
    root: &Path,
    dir: &Path,
    include_vault_unseal_key: bool,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read vault dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("vault dir entry: {e}"))?;
        let p = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        // Reject symlinks fail-closed BEFORE any skip rule so symlinked tmp-backups/vault_unseal.pqkey never bypass checks.
        let meta = fs::symlink_metadata(&p).map_err(|e| format!("stat {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("refusing DR backup: symlink detected inside vault at {}", p.display()));
        }
        if name_str == "tmp-backups" || (!include_vault_unseal_key && name_str == "vault_unseal.pqkey") {
            continue;
        }
        if meta.is_dir() {
            collect_vault_files(root, &p, include_vault_unseal_key, out)?;
        } else if meta.is_file()
            && let Ok(rel) = p.strip_prefix(root)
        {
            let rel_posix = rel
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/");
            if !rel_posix.is_empty() {
                out.push((format!("vault/{rel_posix}"), p));
            }
        }
    }
    Ok(())
}

pub fn ensure_regular_non_symlink(p: &Path, label: &str) -> Result<bool, String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => Err(format!("refusing DR restore: symlink detected at {label} ({})", p.display())),
        Ok(m) => Ok(m.file_type().is_file()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("stat {label} ({}): {e}", p.display())),
    }
}

pub fn ensure_dir_non_symlink(p: &Path, label: &str) -> Result<bool, String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => Err(format!("refusing DR restore: symlink detected at {label} ({})", p.display())),
        Ok(m) if m.file_type().is_dir() => Ok(true),
        Ok(_) => Err(format!("refusing DR restore: non-directory at {label} ({})", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("stat {label} ({}): {e}", p.display())),
    }
}

pub fn safe_rel_path(raw: &str) -> Option<PathBuf> {
    if raw.contains('\\') {
        return None;
    }
    let mut out = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Move a file across paths, falling back to `0600` atomic write if cross-device.
pub fn install_staged_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(p) = dst.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p).map_err(|e| format!("create parent dir {}: {e}", p.display()))?;
    }
    if fs::rename(src, dst).is_ok() {
        Ok(())
    } else {
        let bytes = statera_pqc::read_file_nofollow_0600(src, false)
            .map_err(|e| format!("read staged {}: {e}", src.display()))?;
        write_0600_atomic(dst, &bytes).map_err(|e| format!("write {}: {e}", dst.display()))?;
        let _ = fs::remove_file(src);
        Ok(())
    }
}

#[derive(Debug)]
pub struct RestoreFileLock(fs::File);
impl Drop for RestoreFileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Acquire an OS advisory exclusive lock (`File::try_lock`) on a persistent `0600` inode
/// (auto-released by the kernel on crash/`SIGKILL`, never unlinked to prevent inode races).
pub fn acquire_restore_lock(out_db: &Path) -> Result<RestoreFileLock, String> {
    let parent = db_parent(out_db);
    fs::create_dir_all(&parent).map_err(|e| format!("prepare lock dir: {e}"))?;
    ensure_dir_non_symlink(&parent, "restore lock dir")?;
    let lock_path = parent.join(format!(".{}.restore.lock", db_stem(out_db)));
    ensure_regular_non_symlink(&lock_path, "restore lockfile")?;
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut f = opts.open(&lock_path).map_err(|e| format!("acquire restore lock: {e}"))?;
    let pmeta = fs::symlink_metadata(&lock_path).map_err(|e| format!("stat restore lockfile: {e}"))?;
    let fmeta = f.metadata().map_err(|e| format!("fstat restore lockfile: {e}"))?;
    if !pmeta.file_type().is_file() || !fmeta.file_type().is_file() {
        return Err(format!("refusing DR restore: non-regular or symlink restore lockfile at {}", lock_path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        if pmeta.dev() != fmeta.dev() || pmeta.ino() != fmeta.ino() {
            return Err(format!("refusing DR restore: restore lockfile raced during open at {}", lock_path.display()));
        }
        f.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("fchmod 0600 restore lockfile: {e}"))?;
    }
    match f.try_lock() {
        Ok(()) => {
            use std::io::Write as _;
            let _ = f.set_len(0);
            let _ = writeln!(f, "{}", std::process::id());
            Ok(RestoreFileLock(f))
        }
        Err(std::fs::TryLockError::WouldBlock) => Err(format!(
            "exclusive restore lock '{}' already held; stop any running restore or statera server first",
            lock_path.display()
        )),
        Err(std::fs::TryLockError::Error(e)) => Err(format!("acquire restore lock: {e}")),
    }
}

pub fn backup_target_for_rollback(
    target: &Path,
    rb_dir: &Path,
    slot: &str,
    moved: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let meta = match fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("stat rollback target {}: {e}", target.display())),
    };
    let rb_path = rb_dir.join(slot);
    match fs::rename(target, &rb_path) {
        Ok(()) => {
            moved.push((target.to_path_buf(), rb_path));
            Ok(())
        }
        Err(rename_err) => {
            if meta.file_type().is_file() {
                let bytes = statera_pqc::read_file_nofollow_0600(target, false)
                    .map_err(|e| format!("backup existing {}: {e}", target.display()))?;
                write_0600_atomic(&rb_path, &bytes).map_err(|e| format!("save rollback {}: {e}", rb_path.display()))?;
                fs::remove_file(target).map_err(|e| format!("remove original after rollback copy {}: {e}", target.display()))?;
                moved.push((target.to_path_buf(), rb_path));
                Ok(())
            } else {
                Err(format!("backup target {} for rollback failed: {rename_err}", target.display()))
            }
        }
    }
}

pub fn rollback_moved_targets(moved: &[(PathBuf, PathBuf)]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for (orig, rb) in moved.iter().rev() {
        if let Ok(m) = fs::symlink_metadata(orig) {
            let rm_res = if m.file_type().is_dir() { fs::remove_dir_all(orig) } else { fs::remove_file(orig) };
            if let Err(re) = rm_res {
                let msg = format!("failed to clear partial target {} before rollback: {re}", orig.display());
                eprintln!("[statera][DR_ROLLBACK_ALERT] {msg}");
                errors.push(msg);
                continue;
            }
        }
        if let Err(rename_err) = fs::rename(rb, orig) {
            if fs::symlink_metadata(rb).is_ok_and(|m| m.file_type().is_file()) {
                match statera_pqc::read_file_nofollow_0600(rb, false) {
                    Ok(bytes) => {
                        if let Err(we) = write_0600_atomic(orig, &bytes) {
                            let msg = format!("failed to restore file {} from rollback backup {}: {we}", orig.display(), rb.display());
                            eprintln!("[statera][DR_ROLLBACK_ALERT] {msg}");
                            errors.push(msg);
                        }
                    }
                    Err(re) => {
                        let msg = format!("failed to read rollback backup {} for {}: {re}", rb.display(), orig.display());
                        eprintln!("[statera][DR_ROLLBACK_ALERT] {msg}");
                        errors.push(msg);
                    }
                }
            } else {
                let msg = format!("failed to restore {} from rollback backup {}: {rename_err}", orig.display(), rb.display());
                eprintln!("[statera][DR_ROLLBACK_ALERT] {msg}");
                errors.push(msg);
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}
