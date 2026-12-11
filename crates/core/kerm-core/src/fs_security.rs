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

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{open_private_append_file, restrict_dir_permissions, write_secret_file};

    #[test]
    fn write_and_append_private_files_and_restrict_dir() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("kerm-fs-sec-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        restrict_dir_permissions(&dir)?;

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
            assert_eq!(std::fs::metadata(&dir)?.permissions().mode() & 0o777, 0o700);
            assert_eq!(
                std::fs::metadata(&secret)?.permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(std::fs::metadata(&log)?.permissions().mode() & 0o777, 0o600);
        }

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
