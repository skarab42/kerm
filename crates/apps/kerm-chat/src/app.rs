//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use clap::Parser;
use color_eyre::Result;
use kerm_chat_core::config::{ConfigStore, UserConfig};
use kerm_tui::{
    KeymapRegistry, ThemeRegistry, TuiConfigStore, TuiPreferences, UiConfigStore,
    apply_common_cli_overrides, cli::save_if_overridden,
};
use tracing::info;

use crate::{
    cli::Cli,
    format,
    i18n::{self, format_logout_message},
    runtime,
};

/// Parses CLI arguments and launches the interactive `kerm-chat` TUI.
///
/// # Errors
///
/// Returns an error if logging, the Tokio runtime, or terminal setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    format::init_local_offset();

    let mut args = Cli::parse();
    let (_log_guard, log_path) = kerm_tui::logging::init(
        "kerm-chat",
        args.common.log_file.as_deref(),
        &args.common.log_level,
    )?;

    let store = ConfigStore::new();
    let theme_registry = ThemeRegistry::load_from_dir(&store.themes_dir());
    theme_registry.validate_cli_theme(&mut args.common.theme);
    let keymap_registry = KeymapRegistry::load_from_dir(&store.keymaps_dir());
    keymap_registry.validate_cli_keymap(&mut args.common.keymap);
    let (user_config, tui_prefs) = load_effective_config(&store, &args);
    let locale = i18n::init(user_config.ui.lang.as_deref());
    if args.logout {
        let report = store.clear_token()?;
        println!("{}", format_logout_message(report));
        return Ok(());
    }
    let rt = tokio::runtime::Runtime::new()?;
    if args.common.update {
        rt.block_on(kerm_tui::run_cli_update_printed(
            ("kerm-chat", env!("CARGO_PKG_VERSION")),
            &store.kerm_paths().update_state_path(),
            |k| rust_i18n::t!(k).into_owned(),
        ))?;
        return Ok(());
    }

    let initial_token = store.resolve_token();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?user_config.ui.theme,
        keymap = ?tui_prefs.keymap,
        has_initial_token = initial_token.is_some(),
        log_path = %log_path.display(),
        "starting kerm-chat"
    );

    rt.block_on(runtime::run(
        store,
        (user_config, tui_prefs),
        (theme_registry, keymap_registry),
        initial_token,
    ))
}

fn load_effective_config(store: &ConfigStore, args: &Cli) -> (UserConfig, TuiPreferences) {
    let mut user_config = store.load_config();
    let mut tui_prefs = store.load_tui_preferences();
    apply_common_cli_overrides(store, &args.common, &mut user_config.ui, &mut tui_prefs);
    if let Some(workspace) = &args.workspace {
        user_config.workspace = Some(workspace.clone());
        save_if_overridden(true, || store.save_service_config(&user_config));
    }
    (user_config, tui_prefs)
}
