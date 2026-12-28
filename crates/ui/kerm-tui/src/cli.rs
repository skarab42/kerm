//! Shared CLI flags (`CommonCliArgs`) and override persistence helpers for `kerm` TUI binaries.

use std::{fmt::Display, path::PathBuf};

use tracing::warn;

/// Shared command-line options common to all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct CommonCliArgs {
    /// UI color theme name — built-in, custom `.toml` stem, or `auto` for Mode 2031 light/dark
    /// switching (overrides saved `config.toml`).
    #[arg(long)]
    pub theme: Option<String>,

    /// Keybinding preset or custom `.toml` stem (overrides saved `config.toml`).
    #[arg(long)]
    pub keymap: Option<String>,

    /// Override auto-detected UI language (`en` or `fr`).
    #[arg(long)]
    pub lang: Option<String>,

    /// Override debug log file path (defaults to OS local data directory).
    #[arg(long)]
    pub log_file: Option<PathBuf>,

    /// Tracing log level (`error`, `warn`, `info`, `debug`).
    #[arg(long, default_value = "info")]
    pub log_level: String,

    /// Check for updates and install the latest release if available, then exit.
    #[arg(long)]
    pub update: bool,
}

/// Persists CLI config overrides via `save` when `changed` is `true`, logging a warning on error.
pub fn save_if_overridden<T, E: Display>(
    changed: bool,
    save: impl FnOnce() -> Result<T, E>,
) -> Option<T> {
    if !changed {
        return None;
    }
    match save() {
        Ok(value) => Some(value),
        Err(err) => {
            warn!(error = %err, "failed to persist CLI overrides to config.toml");
            None
        }
    }
}
