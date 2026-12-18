//! Command-line arguments for `kerm-chat`.

use std::path::PathBuf;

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

    /// Override the HTTP API origin (loopback `http://` only; for local demo/test runs).
    #[arg(long, value_name = "URL", env = "KERM_CHAT_API_URL", hide = true)]
    pub(crate) api_url: Option<String>,

    /// Override the Pusher WebSocket URL (loopback `ws://` only; for local demo/test runs).
    #[arg(long, value_name = "URL", env = "KERM_CHAT_WS_URL", hide = true)]
    pub(crate) ws_url: Option<String>,

    /// Use an isolated configuration directory instead of the user's suite config.
    #[arg(long, value_name = "PATH", env = "KERM_CHAT_CONFIG_DIR", hide = true)]
    pub(crate) config_dir: Option<PathBuf>,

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
    fn parses_hidden_endpoint_and_config_dir_flags() -> Result<(), clap::Error> {
        let parsed = Cli::try_parse_from([
            "kerm-chat",
            "--api-url",
            "http://127.0.0.1:8080",
            "--ws-url",
            "ws://127.0.0.1:8080/ws",
            "--config-dir",
            "/tmp/kerm-demo",
        ])?;
        assert_eq!(parsed.api_url.as_deref(), Some("http://127.0.0.1:8080"));
        assert_eq!(parsed.ws_url.as_deref(), Some("ws://127.0.0.1:8080/ws"));
        assert_eq!(parsed.config_dir, Some(PathBuf::from("/tmp/kerm-demo")));
        Ok(())
    }

    #[test]
    fn hidden_flags_are_not_exposed_in_help_output() {
        let help = Cli::command().render_long_help().to_string();
        assert!(!help.contains("--api-url"));
        assert!(!help.contains("--ws-url"));
        assert!(!help.contains("--config-dir"));
    }
}
