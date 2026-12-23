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
        create_dir_0700(parent)?;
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

/// Atomically create a brand-new `0600` file at `path` WITHOUT ever overwriting an existing file.
/// Returns `Ok(true)` if created, `Ok(false)` if another writer already created `path` (`AlreadyExists`).
pub fn write_0600_create_new_atomic(path: &Path, bytes: &[u8]) -> Result<bool, PqcError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_dir_0700(parent)?;
    }
    let suffix = random_token_hex(8)?;
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("statera.secret");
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
    let linked = match fs::hard_link(&tmp_path, path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => match open_0600_create_new(path) {
            Ok(mut dst) => {
                dst.write_all(bytes)?;
                dst.sync_all()?;
                Ok(true)
            }
            Err(ce) if ce.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(ce) => Err(PqcError::Io(ce)),
        },
        Err(e) => Err(PqcError::Io(e)),
    };
    let _ = fs::remove_file(&tmp_path);
    if matches!(linked, Ok(true)) {
        enforce_file_0600(path)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Ok(dir) = fs::File::open(parent)
        {
            let _ = dir.sync_all();
        }
    }
    linked
}

#[cfg(unix)]
fn create_dir_0700(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
    let mut missing = Vec::new();
    let mut cur = path;
    while fs::symlink_metadata(cur).is_err() {
        missing.push(cur.to_path_buf());
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => break,
        }
    }
    let created_target = !missing.is_empty();
    for dir in missing.into_iter().rev() {
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    let dir_f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)?;
    match dir_f.set_permissions(fs::Permissions::from_mode(0o700)) {
        Ok(()) => {
            if (dir_f.metadata()?.mode() & 0o777) != 0o700 {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "secret directory permissions must be 0700"));
            }
        }
        Err(e) if !created_target && e.kind() == std::io::ErrorKind::PermissionDenied && (dir_f.metadata()?.mode() & 0o1000) != 0 => {}
        Err(e) => return Err(e),
    }
    Ok(())
}

#[cfg(not(unix))]
fn create_dir_0700(path: &Path) -> Result<(), std::io::Error> {
    fs::create_dir_all(path)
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

/// Enforce `0600` permissions via `O_NOFOLLOW` + fd `fchmod` (never follows symlinks).
#[cfg(unix)]
pub(crate) fn enforce_file_0600(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    if !f.metadata()?.file_type().is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing chmod on non-regular file"));
    }
    f.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
pub(crate) fn enforce_file_0600(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

/// Atomically open and read a keyfile with `O_NOFOLLOW` (refusing symlinks & non-regular files)
/// and enforce `0600` directly on the open file descriptor (`fchmod`, zero path TOCTOU).
pub fn read_file_nofollow_0600(
    path: &Path,
    enforce_0600: bool,
) -> Result<zeroize::Zeroizing<Vec<u8>>, std::io::Error> {
    use std::io::Read as _;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut f = opts.open(path)?;
    if !f.metadata()?.file_type().is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing non-regular keyfile"));
    }
    #[cfg(unix)]
    if enforce_0600 {
        use std::os::unix::fs::PermissionsExt as _;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = enforce_0600;
    let mut buf = zeroize::Zeroizing::new(Vec::new());
    f.read_to_end(&mut buf)?;
    Ok(buf)
}
