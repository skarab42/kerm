//! Command-line arguments for `kerm-meet`.

use clap::Parser;
use kerm_meet_rt::DisplayName;
use kerm_tui::CommonCliArgs;

/// Terminal user interface for live conferencing in the `kerm` suite.
#[derive(Debug, Clone, Parser)]
#[command(name = "kerm-meet", version, about)]
pub(crate) struct Cli {
    /// Optional room slug or full meeting URL to join immediately.
    pub(crate) room: Option<String>,

    /// Display name shown to other participants (persisted in `config.toml`).
    #[arg(long, value_parser = DisplayName::parse)]
    pub(crate) nick: Option<DisplayName>,

    /// Shared UI and logging options.
    #[command(flatten)]
    pub(crate) common: CommonCliArgs,
}
