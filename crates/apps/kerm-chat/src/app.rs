//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use clap::Parser;
use color_eyre::Result;
use tracing::{info, warn};

use crate::{
    cli::Cli,
    config::{ConfigStore, UserConfig},
    format, i18n, runtime,
};

/// Parses CLI arguments and launches the interactive `kerm-chat` TUI.
///
/// # Errors
///
/// Returns an error if logging, the Tokio runtime, or terminal setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    format::init_local_offset();

    let args = Cli::parse();
    let (_log_guard, log_path) =
        kerm_tui::logging::init("kerm-chat", args.log_file.as_deref(), &args.log_level)?;

    let store = ConfigStore::new();
    let user_config = merge_config(&store, &args);
    let locale = i18n::init(user_config.lang.as_deref());

    let initial_token = store.resolve_token();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?user_config.theme,
        has_initial_token = initial_token.is_some(),
        log_path = %log_path.display(),
        "starting kerm-chat"
    );

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(runtime::run(store, user_config, initial_token))
}

fn merge_config(store: &ConfigStore, args: &Cli) -> UserConfig {
    let mut cfg = store.load_config();
    let has_override = args.theme.is_some() || args.lang.is_some() || args.workspace.is_some();

    if let Some(theme) = args.theme {
        cfg.theme = theme;
    }
    if let Some(lang) = &args.lang {
        cfg.lang = Some(lang.clone());
    }
    if let Some(workspace) = &args.workspace {
        cfg.workspace = Some(workspace.clone());
    }

    if has_override && let Err(err) = store.save_config(&cfg) {
        warn!(error = %err, "failed to persist CLI overrides to config.toml");
    }

    cfg
}
