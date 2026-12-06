//! File-backed `tracing` initialization (never writes to stdout/stderr during TUI execution).

use std::{
    fs::{OpenOptions, create_dir_all},
    path::{Path, PathBuf},
};

use color_eyre::Result;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

/// Initializes non-blocking file logging and returns `(guard, resolved_log_path)`.
pub(crate) fn init(log_file: Option<&Path>, level: &str) -> Result<(WorkerGuard, PathBuf)> {
    let path = resolve_log_path(log_file);
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }

    let file = OpenOptions::new().create(true).append(true).open(&path)?;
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
    override_path.map_or_else(
        || std::env::temp_dir().join("kirck").join("kirck.log"),
        Path::to_path_buf,
    )
}
