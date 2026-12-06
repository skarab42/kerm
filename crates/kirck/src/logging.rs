//! File-backed `tracing` initialization (never writes to stdout/stderr during TUI execution).

use std::{
    fs::{File, OpenOptions, create_dir_all},
    path::{Path, PathBuf},
};

use color_eyre::Result;
use directories::{BaseDirs, ProjectDirs};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

/// Initializes non-blocking file logging and returns `(guard, resolved_log_path)`.
pub(crate) fn init(log_file: Option<&Path>, level: &str) -> Result<(WorkerGuard, PathBuf)> {
    let path = resolve_log_path(log_file);
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
        restrict_dir_permissions(parent)?;
    }

    let file = open_private_log_file(&path)?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_new(level).unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_env_filter(filter)
        .with_ansi(false)
        .init();

    Ok((guard, path))
}

fn resolve_log_path(override_path: Option<&Path>) -> PathBuf {
    if let Some(path) = override_path {
        return path.to_path_buf();
    }
    if let Some(dirs) = ProjectDirs::from("", "", "kirck") {
        return dirs.data_local_dir().join("kirck.log");
    }
    if let Some(base) = BaseDirs::new() {
        return base.home_dir().join(".kirck").join("kirck.log");
    }
    std::env::temp_dir().join("kirck").join("kirck.log")
}

fn open_private_log_file(path: &Path) -> std::io::Result<File> {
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

#[cfg(unix)]
fn restrict_dir_permissions(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches the unix signature for cross-platform callers"
)]
const fn restrict_dir_permissions(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::resolve_log_path;

    #[test]
    fn default_log_path_is_user_private_not_shared_tmp() {
        let path = resolve_log_path(None);
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("kirck.log"));
        assert!(!path.starts_with(std::env::temp_dir().join("kirck")));
    }
}
