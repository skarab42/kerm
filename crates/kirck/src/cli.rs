//! Command-line arguments for `kirck`.

use std::path::PathBuf;

use clap::Parser;

use crate::theme::ThemePreset;

/// Terminal user interface for Infomaniak kChat.
#[derive(Debug, Clone, Parser)]
#[command(name = "kirck", version, about)]
pub(crate) struct Cli {
    /// Pre-select an initial kChat workspace by subdomain.
    #[arg(long)]
    pub(crate) workspace: Option<String>,

    /// Built-in UI color theme (overrides saved `config.toml`).
    #[arg(long, value_enum)]
    pub(crate) theme: Option<ThemePreset>,

    /// Override auto-detected UI language (`en` or `fr`).
    #[arg(long)]
    pub(crate) lang: Option<String>,

    /// Override debug log file path (defaults to OS temp directory).
    #[arg(long)]
    pub(crate) log_file: Option<PathBuf>,

    /// Tracing log level (`error`, `warn`, `info`, `debug`).
    #[arg(long, default_value = "info")]
    pub(crate) log_level: String,
}
