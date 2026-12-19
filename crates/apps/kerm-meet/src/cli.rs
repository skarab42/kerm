//! Command-line arguments for `kerm-meet`.

use clap::Parser;
use kerm_core::{MEET_ARG_FROM_CHAT, MEET_ARG_NICK, MEET_ARG_SUBJECT};
use kerm_meet_rt::DisplayName;
use kerm_tui::CommonCliArgs;

/// Terminal user interface for live conferencing in the `kerm` suite.
#[derive(Debug, Clone, Parser)]
#[command(name = "kerm-meet", version, about)]
pub(crate) struct Cli {
    /// Optional room slug, 10-digit meeting code, or full meeting URL to join immediately.
    pub(crate) room: Option<String>,

    /// Display name shown to other participants (persisted in `config.toml`).
    #[arg(long = MEET_ARG_NICK, value_parser = DisplayName::parse)]
    pub(crate) nick: Option<DisplayName>,

    /// Human-readable room title displayed in the room header (e.g. `#equipe` or `@alice`).
    #[arg(long = MEET_ARG_SUBJECT)]
    pub(crate) subject: Option<String>,

    /// Mark session as launched from `kerm-chat` (shows a subtle return badge).
    #[arg(long = MEET_ARG_FROM_CHAT)]
    pub(crate) from_chat: bool,

    /// Shared UI and logging options.
    #[command(flatten)]
    pub(crate) common: CommonCliArgs,
}
