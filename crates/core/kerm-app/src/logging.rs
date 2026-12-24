//! File-backed `tracing` initialization (never writes to stdout/stderr during TUI execution).

use std::{
    fs::{File, create_dir_all},
    io,
    path::{Path, PathBuf},
};

use kerm_core::{
    KermPaths,
    fs_security::{open_private_append_file, restrict_dir_permissions},
};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

/// Initializes non-blocking file logging for `app_name` and returns `(guard, resolved_log_path)`.
///
/// # Errors
///
/// Returns an error if the log directory or file cannot be created.
pub fn init(
    app_name: &str,
    log_file: Option<&Path>,
    level: &str,
) -> io::Result<(WorkerGuard, PathBuf)> {
    let path = resolve_log_path(app_name, log_file);
    let file = prepare_log_file(&path)?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let (filter, invalid_filter_err) = match EnvFilter::try_new(level) {
        Ok(filter) => (filter, None),
        Err(err) => (EnvFilter::new("info"), Some(err.to_string())),
    };

    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_env_filter(filter)
        .with_ansi(false)
        .init();

    if let Some(err) = invalid_filter_err {
        tracing::warn!(
            requested = level,
            error = %err,
            "invalid log filter directive; falling back to info"
        );
    }

    Ok((guard, path))
}

/// Creates any missing parent directories with restricted permissions and opens `path` for
/// private appending (`0700` dir / `0600` file on Unix).
///
/// # Errors
///
/// Returns an error if the parent directory or log file cannot be created or restricted.
pub fn prepare_log_file(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && !parent.try_exists()?
    {
        create_dir_all(parent)?;
        restrict_dir_permissions(parent)?;
    }

    open_private_append_file(path)
}

fn resolve_log_path(app_name: &str, override_path: Option<&Path>) -> PathBuf {
    if let Some(path) = override_path {
        return path.to_path_buf();
    }
    KermPaths::resolve().log_path(app_name)
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::{prepare_log_file, resolve_log_path};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(name: &str) -> io::Result<Self> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("{name}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            if let Err(err) = fs::remove_dir_all(&self.0) {
                eprintln!(
                    "failed to remove temp directory {}: {err}",
                    self.0.display()
                );
            }
        }
    }

    #[test]
    fn explicit_override_takes_precedence() {
        let custom = Path::new("/tmp/custom-kerm.log");
        assert_eq!(resolve_log_path("kerm-chat", Some(custom)), custom);
    }

    #[test]
    fn default_path_ends_with_app_log_filename() {
        let resolved = resolve_log_path("kerm-meet", None);
        assert_eq!(
            resolved.file_name().and_then(|name| name.to_str()),
            Some("kerm-meet.log")
        );
    }

    #[test]
    fn existing_directory_preserves_permissions_and_restricts_log_file() -> io::Result<()> {
        let dir = TempDirGuard::new("kerm-log-existing")?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
        }

        let log_path = dir.path().join("custom.log");
        let file = prepare_log_file(&log_path)?;
        drop(file);

        assert!(log_path.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(dir.path())?.permissions().mode() & 0o777,
                0o755
            );
            assert_eq!(fs::metadata(&log_path)?.permissions().mode() & 0o777, 0o600);
        }

        Ok(())
    }

    #[test]
    fn newly_created_directory_and_log_file_are_restricted() -> io::Result<()> {
        let root = TempDirGuard::new("kerm-log-new-dir")?;
        let new_parent = root.path().join("nested").join("logs");
        let log_path = new_parent.join("app.log");

        let file = prepare_log_file(&log_path)?;
        drop(file);

        assert!(new_parent.is_dir());
        assert!(log_path.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&new_parent)?.permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(fs::metadata(&log_path)?.permissions().mode() & 0o777, 0o600);
        }

        Ok(())
    }
}
