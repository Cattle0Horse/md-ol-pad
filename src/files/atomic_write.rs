//! Atomic in-place file replacement (write sibling temp file -> preserve permissions -> rename).
//!
//! Avoids `std::fs::write`'s `O_TRUNC` truncation window so crashes, kills, or full disks never
//! leave a user's Markdown file half-written or empty.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Verifies that `path` resolves to a writable regular file (used for batch preflight before any
/// write occurs).
pub(super) fn preflight_writable(path: &Path) -> io::Result<()> {
    let target = fs::canonicalize(path)?;
    let metadata = fs::metadata(&target)?;
    check_writable(&target, &metadata)
}

/// Checks that `path` is a writable regular file before staging a replacement.
pub(super) fn check_writable(path: &Path, metadata: &fs::Metadata) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    if metadata.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "cannot replace a read-only file",
        ));
    }
    fs::OpenOptions::new().write(true).open(path)?;
    Ok(())
}

/// Atomically writes `content` to `path`, following existing symlinks while preserving the
/// symlink itself and the target file's permissions.
pub(super) fn write_atomically(path: &Path, content: &[u8]) -> io::Result<()> {
    let target = match fs::canonicalize(path) {
        Ok(target) => target,
        Err(err)
            if err.kind() == io::ErrorKind::NotFound
                && fs::symlink_metadata(path)
                    .is_err_and(|meta_err| meta_err.kind() == io::ErrorKind::NotFound) =>
        {
            return replace_file(path, content, None);
        }
        Err(err) => return Err(err),
    };
    let metadata = fs::metadata(&target)?;
    check_writable(&target, &metadata)?;
    replace_file(&target, content, Some(metadata.permissions()))
}

fn replace_file(
    target: &Path,
    content: &[u8],
    permissions: Option<fs::Permissions>,
) -> io::Result<()> {
    let (tmp_path, mut file) = create_temp(target, permissions.as_ref())?;
    let result = (|| {
        file.write_all(content)?;
        if let Some(perms) = permissions {
            file.set_permissions(perms)?;
        }
        drop(file);
        fs::rename(&tmp_path, target)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

fn temp_path(target: &Path, counter: u64) -> PathBuf {
    #[cfg(windows)]
    let default_prefix = b'-';
    #[cfg(not(windows))]
    let default_prefix = b'.';

    let prefix = if target
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(&[default_prefix]))
    {
        '_'
    } else {
        char::from(default_prefix)
    };

    // Fit the Windows 8.3 short-name convention so temp names stay short beside long paths.
    #[cfg(windows)]
    let name = format!(
        "{prefix}{:07x}.tmp",
        (u64::from(std::process::id()) ^ counter) & 0x0fff_ffff
    );
    #[cfg(not(windows))]
    let name = format!("{prefix}md-ol-pad-tmp.{}.{counter}", std::process::id());

    target.with_file_name(name)
}

fn create_temp(
    target: &Path,
    permissions: Option<&fs::Permissions>,
) -> io::Result<(PathBuf, fs::File)> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);

    #[cfg(unix)]
    if permissions.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = permissions;

    for _ in 0..128 {
        let path = temp_path(target, TEMP_COUNTER.fetch_add(1, Ordering::Relaxed));
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no unused temporary filename",
    ))
}
