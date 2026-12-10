//! Atomic `0600` secret file persistence & zeroizing [`SecretString`] wrapper.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use serde::Deserialize;
use zeroize::Zeroize;

use crate::{PqcError, random_token_hex};

/// Zeroizing secret string wrapper whose `Debug` impl always prints `[REDACTED]`.
#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Atomically write `bytes` to `path` with strict `0600` mode, `create_new` temp, `sync_all`,
/// rename, and parent-directory fsync (eliminates umask leaks and mid-write truncation).
pub fn write_0600_atomic(path: &Path, bytes: &[u8]) -> Result<(), PqcError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
        enforce_dir_0700(parent);
    }
    let suffix = random_token_hex(8)?;
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("statera.secret");
    let tmp_path = path.with_file_name(format!(".{fname}.{suffix}.tmp"));
    let mut f = open_0600_create_new(&tmp_path)?;
    let write_res = (|| -> Result<(), std::io::Error> {
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    drop(f);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(PqcError::Io(e));
    }
    fs::rename(&tmp_path, path)?;
    enforce_file_0600(path)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(dir) = fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(unix)]
fn open_0600_create_new(path: &Path) -> Result<fs::File, std::io::Error> {
    use std::os::unix::fs::OpenOptionsExt as _;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_0600_create_new(path: &Path) -> Result<fs::File, std::io::Error> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
pub(crate) fn enforce_file_0600(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
pub(crate) fn enforce_file_0600(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(unix)]
fn enforce_dir_0700(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn enforce_dir_0700(_path: &Path) {}
