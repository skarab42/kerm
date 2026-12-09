//! File-backed `tracing` initialization (never writes to stdout/stderr during TUI execution).

use std::{
    fs::create_dir_all,
    path::{Path, PathBuf},
};

use color_eyre::Result;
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
) -> Result<(WorkerGuard, PathBuf)> {
    let path = resolve_log_path(app_name, log_file);
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
        restrict_dir_permissions(parent)?;
    }

    let file = open_private_append_file(&path)?;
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

fn resolve_log_path(app_name: &str, override_path: Option<&Path>) -> PathBuf {
    if let Some(path) = override_path {
        return path.to_path_buf();
    }
    KermPaths::resolve().log_path(app_name)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::resolve_log_path;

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
}
