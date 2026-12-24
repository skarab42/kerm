//! Command-line arguments for `kerm-meet`.

use std::path::PathBuf;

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

    /// Override the XMPP WebSocket URL (loopback `ws://` only; for local demo/test runs).
    #[arg(long, value_name = "URL", env = "KERM_MEET_WS_URL", hide = true)]
    pub(crate) ws_url: Option<String>,

    /// Use an isolated configuration directory instead of the user's suite config.
    #[arg(long, value_name = "PATH", env = "KERM_MEET_CONFIG_DIR", hide = true)]
    pub(crate) config_dir: Option<PathBuf>,

    /// Directory of `<name>.png` portraits for loopback mock video frames.
    #[arg(
        long,
        value_name = "PATH",
        env = "KERM_MEET_MOCK_VIDEO_DIR",
        hide = true
    )]
    pub(crate) mock_video_dir: Option<PathBuf>,

    /// Shared UI and logging options.
    #[command(flatten)]
    pub(crate) common: CommonCliArgs,
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use clap::{CommandFactory, Parser};

    use super::Cli;

    #[test]
    fn parses_hidden_ws_url_config_dir_and_mock_video_dir_flags() -> Result<(), clap::Error> {
        let parsed = Cli::try_parse_from([
            "kerm-meet",
            "--ws-url",
            "ws://127.0.0.1:8080/xmpp-websocket",
            "--config-dir",
            "/tmp/kerm-meet-mock",
            "--mock-video-dir",
            "/tmp/kerm-meet-assets",
        ])?;
        assert_eq!(
            parsed.ws_url.as_deref(),
            Some("ws://127.0.0.1:8080/xmpp-websocket")
        );
        assert_eq!(
            parsed.config_dir,
            Some(PathBuf::from("/tmp/kerm-meet-mock"))
        );
        assert_eq!(
            parsed.mock_video_dir,
            Some(PathBuf::from("/tmp/kerm-meet-assets"))
        );
        Ok(())
    }

    #[test]
    fn hidden_flags_are_not_exposed_in_help_output() {
        let help = Cli::command().render_long_help().to_string();
        assert!(!help.contains("--ws-url"));
        assert!(!help.contains("--config-dir"));
        assert!(!help.contains("--mock-video-dir"));
    }
}
