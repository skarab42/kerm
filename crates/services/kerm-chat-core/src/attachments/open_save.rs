//! Safe OS launcher and Downloads/temp-cache file saving helpers.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
};

use kerm_core::{KermPaths, fs_security::restrict_dir_permissions};
use thiserror::Error;

/// Locale-agnostic file save or OS launch error.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FileSaveError {
    /// Failed to write attachment to Downloads directory.
    #[error("failed to save attachment '{0}'")]
    SaveFailed(String),
    /// Refused to launch an executable or script attachment.
    #[error("refused to open executable attachment '{0}'")]
    OpenBlocked(String),
    /// Failed to prepare or launch a file/URL in the OS default application.
    #[error("failed to open target '{0}'")]
    OpenFailed(String),
}

/// File extensions refused by external OS launch (`o`) to prevent accidental code execution.
const BLOCKED_OPEN_EXTENSIONS: &[&str] = &[
    "app", "bash", "bat", "cmd", "com", "command", "cpl", "desktop", "dll", "dmg", "exe", "hta",
    "jar", "js", "jse", "lnk", "msi", "msp", "pif", "pkg", "ps1", "psd1", "psm1", "reg", "scf",
    "scr", "sh", "sys", "url", "vbe", "vbs", "wsf", "wsh", "zsh",
];

/// Returns `true` if `filename` has an executable or script extension unsafe for direct OS launch.
#[must_use]
pub(super) fn is_blocked_executable_extension(filename: &str) -> bool {
    Path::new(filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            BLOCKED_OPEN_EXTENSIONS
                .iter()
                .any(|blocked| ext.eq_ignore_ascii_case(blocked))
        })
}

/// Sanitizes a remote filename to a safe single-segment basename across Windows/macOS/Linux.
#[must_use]
pub(super) fn sanitize_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment")
        .trim();
    let cleaned: String = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        "attachment".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Writes `bytes` into the user's Downloads directory (deduplicating collisions) and returns the path.
///
/// # Errors
///
/// Returns [`FileSaveError::SaveFailed`] if the directory or file cannot be written.
pub fn save_bytes_to_downloads(filename: &str, bytes: &[u8]) -> Result<PathBuf, FileSaveError> {
    let dir = resolve_downloads_dir();
    let safe = sanitize_filename(filename);
    save_bytes_in_dir(&dir, &safe, bytes).map_err(|err| {
        log_save_io_error(&dir, &safe, &err, "downloads");
        FileSaveError::SaveFailed(filename.to_owned())
    })
}

fn save_bytes_in_dir(dir: &Path, safe_name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    write_unique_file_in_dir(dir, safe_name, bytes, false)
}

/// Writes `bytes` into a user-private cache directory (`0700`/`0600` on Unix) for OS opening.
///
/// Refuses executable and script extensions so pressing `o` cannot directly execute remote files.
///
/// # Errors
///
/// Returns [`FileSaveError::OpenBlocked`] for executable/script extensions, or
/// [`FileSaveError::OpenFailed`] if writing the temporary file fails.
pub fn save_bytes_to_temp_open(filename: &str, bytes: &[u8]) -> Result<PathBuf, FileSaveError> {
    let safe = sanitize_filename(filename);
    if is_blocked_executable_extension(&safe) {
        return Err(FileSaveError::OpenBlocked(safe));
    }
    let dir = resolve_private_open_dir();
    write_temp_open_in_dir(&dir, &safe, bytes).map_err(|err| {
        log_save_io_error(&dir, &safe, &err, "open-cache");
        FileSaveError::OpenFailed(filename.to_owned())
    })
}

fn log_save_io_error(dir: &Path, safe_name: &str, err: &std::io::Error, target: &str) {
    tracing::warn!(
        target_dir = target,
        dir = %dir.display(),
        filename = %safe_name,
        error = %err,
        "failed to save attachment"
    );
}

fn resolve_private_open_dir() -> PathBuf {
    KermPaths::resolve().data_dir().join("open-cache")
}

fn write_temp_open_in_dir(dir: &Path, safe_name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    restrict_dir_permissions(dir)?;
    write_unique_file_in_dir(dir, safe_name, bytes, true)
}

fn write_unique_file_in_dir(
    dir: &Path,
    safe_name: &str,
    bytes: &[u8],
    private_mode: bool,
) -> std::io::Result<PathBuf> {
    let (dest, mut file) = create_unique_file(dir, safe_name, private_mode)?;
    if let Err(err) = write_and_flush(&mut file, bytes, private_mode) {
        drop(file);
        if let Err(cleanup_err) = std::fs::remove_file(&dest) {
            tracing::debug!(
                path = %dest.display(),
                error = %cleanup_err,
                "failed to remove partial file after write error"
            );
        }
        return Err(err);
    }
    Ok(dest)
}

fn write_and_flush(
    file: &mut std::fs::File,
    bytes: &[u8],
    private_mode: bool,
) -> std::io::Result<()> {
    #[cfg(unix)]
    if private_mode {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = private_mode;
    file.write_all(bytes)?;
    file.flush()
}

#[cfg(unix)]
fn create_new_options(private_mode: bool) -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    if private_mode {
        opts.mode(0o600);
    }
    opts
}

#[cfg(not(unix))]
fn create_new_options(_private_mode: bool) -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    opts
}

/// Launches a local file path or `http(s)://` URL in the OS default application without shell parsing.
///
/// # Errors
///
/// Returns [`FileSaveError::OpenFailed`] if the OS launcher cannot be spawned.
pub fn open_target_in_os(target: &str) -> Result<(), FileSaveError> {
    kerm_app::os::open_target_in_os(target).map_err(|err| {
        tracing::warn!(error = %err, "failed to launch target in OS default application");
        FileSaveError::OpenFailed(target.to_owned())
    })
}

fn resolve_downloads_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(Path::to_path_buf))
        .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}

fn create_unique_file(
    dir: &Path,
    filename: &str,
    private_mode: bool,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let opts = create_new_options(private_mode);
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|e| e.to_str());
    let candidates = std::iter::once(dir.join(filename)).chain((1..=999_u16).map(|n| match ext {
        Some(e) if !e.is_empty() => dir.join(format!("{stem} ({n}).{e}")),
        _ => dir.join(format!("{stem} ({n})")),
    }));
    for candidate in candidates {
        match opts.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "exhausted unique filename suffixes",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_strips_paths_and_reserved_chars() {
        assert_eq!(sanitize_filename("../../evil/foo:bar*.png"), "foobar.png");
        assert_eq!(sanitize_filename("..."), "attachment");
    }

    #[test]
    fn blocks_executable_and_script_extensions_on_open() {
        for bad in [
            "invoice.pdf.exe",
            "SCRIPT.PS1",
            "run.bat",
            "launch.cmd",
            "shortcut.lnk",
            "evil.desktop",
            "shell.command",
        ] {
            assert!(is_blocked_executable_extension(bad), "should block {bad}");
            assert!(save_bytes_to_temp_open(bad, b"payload").is_err());
        }
        for ok in ["report.pdf", "photo.png", "notes.md", "archive.zip"] {
            assert!(!is_blocked_executable_extension(ok), "should allow {ok}");
        }
    }

    #[test]
    fn temp_open_writes_unique_private_files() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("kerm-open-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let first = write_temp_open_in_dir(&dir, "report.txt", b"hello")?;
        let second = write_temp_open_in_dir(&dir, "report.txt", b"world")?;
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first)?, b"hello");
        assert_eq!(std::fs::read(&second)?, b"world");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir)?.permissions().mode() & 0o777, 0o700);
            assert_eq!(
                std::fs::metadata(&first)?.permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    fn assert_concurrent_saves_preserve_payloads<F>(prefix: &str, save_fn: F) -> std::io::Result<()>
    where
        F: Fn(&Path, &str, &[u8]) -> std::io::Result<PathBuf> + Sync,
    {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;

        let result = (|| -> std::io::Result<()> {
            for round in 0..32_u32 {
                let name = format!("report-{round}.txt");
                let barrier = std::sync::Barrier::new(2);
                let (res_a, res_b) = std::thread::scope(|s| {
                    let h1 = s.spawn(|| {
                        barrier.wait();
                        save_fn(&dir, &name, b"payload-alpha")
                    });
                    let h2 = s.spawn(|| {
                        barrier.wait();
                        save_fn(&dir, &name, b"payload-beta")
                    });
                    (
                        h1.join()
                            .map_err(|_| std::io::Error::other("thread A panicked")),
                        h2.join()
                            .map_err(|_| std::io::Error::other("thread B panicked")),
                    )
                });
                let path_a = res_a??;
                let path_b = res_b??;
                assert_ne!(path_a, path_b, "round {round}: concurrent saves collided");
                assert_eq!(std::fs::read(&path_a)?, b"payload-alpha");
                assert_eq!(std::fs::read(&path_b)?, b"payload-beta");
            }
            Ok(())
        })();

        let cleanup = std::fs::remove_dir_all(&dir);
        result.and(cleanup)
    }

    #[test]
    fn concurrent_download_saves_preserve_both_payloads() -> std::io::Result<()> {
        assert_concurrent_saves_preserve_payloads("kerm-concurrent-dl-test", save_bytes_in_dir)
    }

    #[test]
    fn concurrent_temp_open_saves_preserve_both_payloads() -> std::io::Result<()> {
        assert_concurrent_saves_preserve_payloads(
            "kerm-concurrent-open-test",
            write_temp_open_in_dir,
        )
    }

    fn assert_already_exists(res: &std::io::Result<PathBuf>, label: &str) {
        assert!(
            matches!(res, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists),
            "expected AlreadyExists on {label}, got: {res:?}"
        );
    }

    #[test]
    fn suffix_exhaustion_preserves_existing_files() -> std::io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("kerm-exhausted-suffix-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;

        let result = (|| -> std::io::Result<()> {
            let base = dir.join("report.txt");
            std::fs::write(&base, b"original-base")?;
            for n in 1..=999_u16 {
                std::fs::write(
                    dir.join(format!("report ({n}).txt")),
                    format!("occupied-{n}"),
                )?;
            }

            assert_already_exists(
                &save_bytes_in_dir(&dir, "report.txt", b"new-download"),
                "download suffix exhaustion",
            );
            assert_already_exists(
                &write_temp_open_in_dir(&dir, "report.txt", b"new-open"),
                "temp-open suffix exhaustion",
            );

            assert_eq!(std::fs::read(&base)?, b"original-base");
            for n in 1..=999_u16 {
                assert_eq!(
                    std::fs::read(dir.join(format!("report ({n}).txt")))?,
                    format!("occupied-{n}").as_bytes()
                );
            }
            Ok(())
        })();

        let cleanup = std::fs::remove_dir_all(&dir);
        result.and(cleanup)
    }
}
