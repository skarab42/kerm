//! Command-line arguments for `kerm-chat`.

use clap::Parser;
use kerm_tui::CommonCliArgs;

/// Terminal user interface for team chat in the `kerm` suite.
#[derive(Debug, Clone, Parser)]
#[command(name = "kerm-chat", version, about)]
pub(crate) struct Cli {
    /// Pre-select an initial workspace by subdomain.
    #[arg(long)]
    pub(crate) workspace: Option<String>,

    /// Clear stored API tokens (OS keyring and .env) and exit.
    #[arg(long)]
    pub(crate) logout: bool,

    /// Shared UI and logging options.
    #[command(flatten)]
    pub(crate) common: CommonCliArgs,
}
