//! Cross-platform private directory and secret-file permission helpers (`0700` / `0600` on Unix).

use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Returns a privacy-safe basename for structured logging (never a full local path).
///
/// Falls back to `"<unnamed>"` for empty paths, root paths, or non-UTF-8 filenames.
#[must_use]
pub fn log_filename(path: &Path) -> &str {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .filter(|name| !name.is_empty())
        .unwrap_or("<unnamed>")
}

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

/// Opens `path` with caller-supplied [`OpenOptions`] and enforces owner-only (`0600`)
/// permissions on Unix both at creation time and post-open.
fn open_private_file(path: &Path, configure: impl FnOnce(&mut OpenOptions)) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    configure(&mut opts);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

/// Writes `content` to `path` with owner-only (`0600`) permissions on Unix.
///
/// # Errors
///
/// Returns an [`io::Error`] if the file cannot be created, restricted, or written.
pub fn write_secret_file(path: &Path, content: &str) -> io::Result<()> {
    let mut file = open_private_file(path, |opts| {
        opts.create(true).write(true).truncate(true);
    })?;
    file.write_all(content.as_bytes())?;
    file.flush()
}

/// Opens `path` for appending with owner-only (`0600`) permissions on Unix.
///
/// # Errors
///
/// Returns an [`io::Error`] if the file cannot be created or restricted.
pub fn open_private_append_file(path: &Path) -> io::Result<File> {
    open_private_file(path, |opts| {
        opts.create(true).append(true);
    })
}

/// Atomically writes `content` to `path` by writing to a unique temporary file in the same
/// directory, syncing it to disk, and renaming it over `path` (replacing any existing file).
///
/// # Errors
///
/// Returns an [`io::Error`] if creating the parent directory, creating/writing/syncing the
/// temporary file, or atomically renaming it into place fails.
pub fn write_file_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let (tmp_path, mut file) = create_unique_temp_file(parent, path)?;
    let mut guard = TempFileGuard {
        path: &tmp_path,
        active: true,
    };
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp_path, path)?;
    guard.active = false;
    Ok(())
}

fn create_unique_temp_file(parent: &Path, target: &Path) -> io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stem = target
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("kerm");
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{stem}.tmp.{pid}.{seq}"));
        match open_private_file(&candidate, |opts| {
            opts.write(true).create_new(true);
        }) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "failed to allocate unique temporary file",
    ))
}

struct TempFileGuard<'a> {
    path: &'a Path,
    active: bool,
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.active
            && let Err(err) = std::fs::remove_file(self.path)
            && err.kind() != io::ErrorKind::NotFound
        {
            tracing::debug!(
                filename = %log_filename(self.path),
                error = %err,
                "failed to clean up temp file"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Write, path::Path};

    use super::{
        log_filename, open_private_append_file, restrict_dir_permissions, write_file_atomic,
        write_secret_file,
    };

    #[test]
    fn log_filename_returns_basename_or_fallback() {
        assert_eq!(
            log_filename(Path::new("/home/alice/.config/kerm/config.toml")),
            "config.toml"
        );
        assert_eq!(
            log_filename(Path::new("/home/alice/.config/kerm/themes/")),
            "themes"
        );
        assert_eq!(log_filename(Path::new("state.json")), "state.json");
        assert_eq!(log_filename(Path::new("")), "<unnamed>");
        assert_eq!(log_filename(Path::new("/")), "<unnamed>");
        assert_eq!(log_filename(Path::new("..")), "<unnamed>");

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let non_utf8 = std::ffi::OsStr::from_bytes(b"/tmp/bad-\xff.log");
            assert_eq!(log_filename(Path::new(non_utf8)), "<unnamed>");
        }

        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            let non_utf8 = std::ffi::OsString::from_wide(&[0xD800]);
            assert_eq!(log_filename(Path::new(&non_utf8)), "<unnamed>");
        }
    }

    #[test]
    fn write_and_append_private_files_and_restrict_dir() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        restrict_dir_permissions(dir)?;

        let secret = dir.join("secret.env");
        write_secret_file(&secret, "KERM_API_TOKEN=abc\n")?;
        assert_eq!(std::fs::read_to_string(&secret)?, "KERM_API_TOKEN=abc\n");

        let log = dir.join("app.log");
        {
            let mut file = open_private_append_file(&log)?;
            writeln!(file, "line1")?;
        }
        {
            let mut file = open_private_append_file(&log)?;
            writeln!(file, "line2")?;
        }
        assert_eq!(std::fs::read_to_string(&log)?, "line1\nline2\n");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir)?.permissions().mode() & 0o777, 0o700);
            assert_eq!(
                std::fs::metadata(&secret)?.permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(std::fs::metadata(&log)?.permissions().mode() & 0o777, 0o600);
        }

        Ok(())
    }

    #[test]
    fn write_file_atomic_creates_overwrites_and_leaves_no_temp_files() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let target = dir.join("nested").join("state.json");

        write_file_atomic(&target, b"{\"v\":1}")?;
        assert_eq!(std::fs::read_to_string(&target)?, "{\"v\":1}");

        write_file_atomic(&target, b"{\"v\":2}")?;
        assert_eq!(std::fs::read_to_string(&target)?, "{\"v\":2}");

        let entries: Vec<_> =
            std::fs::read_dir(dir.join("nested"))?.collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(entries.len(), 1);

        Ok(())
    }
}
