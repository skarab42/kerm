//! Command-line arguments for `kerm-meet`.

use std::path::PathBuf;

use clap::Parser;
use kerm_tui::ThemePreset;

/// Terminal user interface for live conferencing in the `kerm` suite.
#[derive(Debug, Clone, Parser)]
#[command(name = "kerm-meet", version, about)]
pub(crate) struct Cli {
    /// Optional room slug or full meeting URL to join immediately.
    pub(crate) room: Option<String>,

    /// Display name shown to other participants (persisted in `config.toml`).
    #[arg(long)]
    pub(crate) nick: Option<String>,

    /// Built-in UI color theme (overrides saved `config.toml`).
    #[arg(long, value_enum)]
    pub(crate) theme: Option<ThemePreset>,

    /// Override auto-detected UI language (`en` or `fr`).
    #[arg(long)]
    pub(crate) lang: Option<String>,

    /// Override debug log file path (defaults to OS local data directory).
    #[arg(long)]
    pub(crate) log_file: Option<PathBuf>,

    /// Tracing log level (`error`, `warn`, `info`, `debug`).
    #[arg(long, default_value = "info")]
    pub(crate) log_level: String,
}
