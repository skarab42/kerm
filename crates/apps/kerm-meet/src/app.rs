//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use clap::Parser;
use color_eyre::Result;
use kerm_tui::{UiConfigStore, cli::save_if_overridden};
use tracing::info;

use crate::{cli::Cli, config::ConfigStore, i18n, runtime};

/// Parses CLI arguments and launches the interactive `kerm-meet` TUI.
///
/// # Errors
///
/// Returns an error if logging, the Tokio runtime, or terminal setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    kerm_tui::init_local_offset();

    let args = Cli::parse();
    let (_log_guard, log_path) = kerm_tui::logging::init(
        "kerm-meet",
        args.common.log_file.as_deref(),
        &args.common.log_level,
    )?;

    let store = ConfigStore::new();
    let mut cfg = store.load_config();
    let ui_changed = cfg.ui.apply_cli_overrides(&args.common);
    if let Some(ui) = save_if_overridden(ui_changed, || {
        store.update_ui_preferences(|ui| {
            ui.apply_cli_overrides(&args.common);
        })
    }) {
        cfg.ui = ui;
    }
    if let Some(nick) = &args.nick {
        cfg.nick.clone_from(nick);
        save_if_overridden(true, || store.save_service_config(&cfg));
    }
    let locale = i18n::init(cfg.ui.lang.as_deref());

    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?cfg.ui.theme,
        has_initial_room = args.room.is_some(),
        log_path = %log_path.display(),
        "starting kerm-meet"
    );

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(runtime::run(store, cfg, args.room))
}
