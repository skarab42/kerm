//! Cross-platform private directory and secret-file permission helpers (`0700` / `0600` on Unix).

use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
};

/// Restricts directory permissions to owner-only (`0700`) on Unix platforms.
///
/// # Errors
///
/// Returns an [`io::Error`] if permissions cannot be updated on Unix.
#[cfg(unix)]
pub fn restrict_dir_permissions(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// No-op on non-Unix platforms (matches Unix signature for cross-platform callers).
///
/// # Errors
///
/// Always returns `Ok(())` on non-Unix platforms.
#[cfg(not(unix))]
pub const fn restrict_dir_permissions(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// Writes `content` to `path` with owner-only (`0600`) permissions on Unix.
///
/// # Errors
///
/// Returns an [`io::Error`] if the file cannot be created, restricted, or written.
pub fn write_secret_file(path: &Path, content: &str) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(content.as_bytes())?;
    file.flush()
}

/// Opens `path` for appending with owner-only (`0600`) permissions on Unix.
///
/// # Errors
///
/// Returns an [`io::Error`] if the file cannot be created or restricted.
pub fn open_private_append_file(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}
