//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use clap::Parser;
use color_eyre::Result;
use tracing::{info, warn};

use crate::{
    cli::Cli,
    config::{ConfigStore, MeetConfig},
    i18n, runtime,
};

/// Parses CLI arguments and launches the interactive `kerm-meet` TUI.
///
/// # Errors
///
/// Returns an error if logging, the Tokio runtime, or terminal setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    kerm_tui::init_local_offset();

    let args = Cli::parse();
    let (_log_guard, log_path) =
        kerm_tui::logging::init("kerm-meet", args.log_file.as_deref(), &args.log_level)?;

    let store = ConfigStore::new();
    let cfg = merge_config(&store, &args);
    let locale = i18n::init(cfg.lang.as_deref());

    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?cfg.theme,
        has_initial_room = args.room.is_some(),
        log_path = %log_path.display(),
        "starting kerm-meet"
    );

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(runtime::run(store, cfg, args.room))
}

fn merge_config(store: &ConfigStore, args: &Cli) -> MeetConfig {
    let mut cfg = store.load_config();
    let has_override = args.theme.is_some() || args.lang.is_some() || args.nick.is_some();

    if let Some(theme) = args.theme {
        cfg.theme = theme;
    }
    if let Some(lang) = &args.lang {
        cfg.lang = Some(lang.clone());
    }
    if let Some(nick) = &args.nick {
        cfg.nick.clone_from(nick);
    }

    if has_override && let Err(err) = store.save_config(&cfg) {
        warn!(error = %err, "failed to persist CLI overrides to config.toml");
    }

    cfg
}
