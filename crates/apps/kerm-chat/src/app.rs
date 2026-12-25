//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use std::path::Path;

use clap::Parser;
use color_eyre::{Result, eyre::bail};
use kerm_chat_core::config::{ConfigStore, UserConfig};
use kerm_core::KermPaths;
use kerm_tui::{
    KeymapRegistry, ThemeRegistry, TuiConfigStore, TuiPreferences, UiConfigStore,
    apply_common_cli_overrides, cli::save_if_overridden,
};
use rust_i18n::t;
use tracing::info;

use crate::{
    cli::Cli,
    format,
    i18n::{self, format_logout_message},
    runtime::{self, parse_cli_endpoints},
};

/// Parses CLI arguments and launches the interactive `kerm-chat` TUI.
///
/// # Errors
///
/// Returns an error if CLI overrides are invalid, or if logging, the Tokio runtime, or terminal
/// setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    format::init_local_offset();

    let mut args = Cli::parse();
    let _ = i18n::init(args.common.lang.as_deref());
    let endpoints = parse_cli_endpoints(args.api_url.as_deref(), args.ws_url.as_deref())?;
    let store = build_config_store(args.config_dir.as_deref())?;
    let log_override = resolve_log_override(&args);
    let (_log_guard, log_path) =
        kerm_tui::logging::init("kerm-chat", log_override.as_deref(), &args.common.log_level)?;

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
            |k| t!(k).into_owned(),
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
        has_endpoint_override = endpoints.is_overridden(),
        log_file = %kerm_core::log_filename(&log_path),
        "starting kerm-chat"
    );

    rt.block_on(runtime::run(
        store,
        (user_config, tui_prefs),
        (theme_registry, keymap_registry),
        initial_token,
        endpoints,
    ))
}

fn resolve_log_override(args: &Cli) -> Option<std::path::PathBuf> {
    args.common.log_file.clone().or_else(|| {
        args.config_dir
            .as_ref()
            .map(|dir| dir.join("kerm-chat.log"))
    })
}

fn build_config_store(config_dir: Option<&Path>) -> Result<ConfigStore> {
    match config_dir {
        Some(dir) if dir.as_os_str().is_empty() => bail!(t!("error.empty_config_dir")),
        Some(dir) => Ok(ConfigStore::isolated(KermPaths::from_dir(
            dir.to_path_buf(),
            true,
        ))),
        None => Ok(ConfigStore::new()),
    }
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use kerm_chat_core::config::UserConfig;
    use kerm_tui::{TuiConfigStore, UiConfigStore};

    use super::build_config_store;

    #[test]
    fn custom_config_dir_isolates_all_store_paths_and_reads_writes()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = build_config_store(Some(dir.path()))?;

        assert_eq!(store.kerm_paths().config_dir(), dir.path());
        assert_eq!(store.env_path(), dir.path().join(".env"));
        assert_eq!(store.themes_dir(), dir.path().join("themes"));
        assert_eq!(store.keymaps_dir(), dir.path().join("keymaps"));
        assert!(
            store
                .kerm_paths()
                .update_state_path()
                .starts_with(dir.path())
        );

        let cfg = UserConfig {
            workspace: Some("demo".to_owned()),
            ..UserConfig::default()
        };
        store.save_service_config(&cfg)?;
        assert!(dir.path().join("config.toml").exists());
        assert_eq!(store.load_config().workspace.as_deref(), Some("demo"));

        store.save_command_history(&["/theme tokyo".to_owned()], |_| true)?;
        assert_eq!(
            store.load_command_history(|_| true),
            vec!["/theme tokyo".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn rejects_empty_config_dir() {
        assert!(build_config_store(Some(Path::new(""))).is_err());
    }
}
