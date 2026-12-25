//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use std::path::{Path, PathBuf};

use clap::Parser;
use color_eyre::{Result, eyre::bail};
use kerm_core::{BearerToken, ENV_MEET_JWT, KermPaths};
use kerm_meet_rt::DisplayName;
use kerm_tui::{
    KeymapRegistry, ThemeRegistry, UiConfigStore, apply_common_cli_overrides,
    cli::save_if_overridden, sanitize_terminal_text,
};
use rust_i18n::t;
use tracing::{info, warn};

use crate::{
    cli::Cli,
    config::{ConfigStore, MeetConfig},
    i18n,
    runtime::{self, EndpointOverrides, LaunchOptions},
};

/// Parses CLI arguments and launches the interactive `kerm-meet` TUI.
///
/// # Errors
///
/// Returns an error if logging, the Tokio runtime, or terminal setup fails.
pub fn run_cli() -> Result<()> {
    color_eyre::install()?;
    kerm_tui::init_local_offset();

    let mut args = Cli::parse();
    let _ = i18n::init(args.common.lang.as_deref());
    let endpoints = EndpointOverrides::from_cli(args.ws_url.as_deref())?;
    let store = build_config_store(args.config_dir.as_deref())?;
    let log_override = resolve_log_override(&args);
    let (_log_guard, log_path) =
        kerm_tui::logging::init("kerm-meet", log_override.as_deref(), &args.common.log_level)?;

    let registries = load_and_validate_registries(&store, &mut args);
    let mut cfg = store.load_config();
    apply_common_cli_overrides(&store, &args.common, &mut cfg.ui, &mut cfg.tui);
    let has_persisted_nick = store.has_persisted_nick();
    apply_cli_nick_override(&store, &mut cfg, args.nick.as_ref());
    let locale = i18n::init(cfg.ui.lang.as_deref());
    let rt = tokio::runtime::Runtime::new()?;
    if args.common.update {
        rt.block_on(kerm_tui::run_cli_update_printed(
            ("kerm-meet", env!("CARGO_PKG_VERSION")),
            &store.kerm_paths().update_state_path(),
            |k| t!(k).into_owned(),
        ))?;
        return Ok(());
    }

    let launch = build_launch_options(&args, has_persisted_nick, endpoints);
    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?cfg.ui.theme,
        keymap = ?cfg.tui.keymap,
        has_initial_room = launch.initial_room.is_some(),
        has_endpoint_override = launch.endpoints.is_overridden(),
        from_chat = launch.from_chat,
        log_file = %kerm_core::log_filename(&log_path),
        "starting kerm-meet"
    );

    rt.block_on(runtime::run(store, cfg, registries, launch))
}

fn load_and_validate_registries(
    store: &ConfigStore,
    args: &mut Cli,
) -> (ThemeRegistry, KeymapRegistry) {
    let theme_registry = ThemeRegistry::load_from_dir(&store.themes_dir());
    theme_registry.validate_cli_theme(&mut args.common.theme);
    let keymap_registry = KeymapRegistry::load_from_dir(&store.keymaps_dir());
    keymap_registry.validate_cli_keymap(&mut args.common.keymap);
    (theme_registry, keymap_registry)
}

fn resolve_log_override(args: &Cli) -> Option<PathBuf> {
    args.common
        .log_file
        .clone()
        .or_else(|| args.config_dir.as_deref().map(|d| d.join("kerm-meet.log")))
}

fn build_config_store(config_dir: Option<&Path>) -> Result<ConfigStore> {
    let Some(dir) = config_dir else {
        return Ok(ConfigStore::new());
    };
    if dir.as_os_str().is_empty() {
        bail!(t!("error.empty_config_dir"));
    }
    Ok(ConfigStore::isolated(KermPaths::from_dir(
        dir.to_path_buf(),
        true,
    )))
}

fn build_launch_options(
    args: &Cli,
    has_persisted_nick: bool,
    endpoints: EndpointOverrides,
) -> LaunchOptions {
    let initial_jwt = std::env::var(ENV_MEET_JWT).ok().and_then(|raw| {
        BearerToken::parse(&raw)
            .inspect_err(|err| warn!(%err, "ignoring invalid KERM_MEET_JWT"))
            .ok()
    });
    let subject = args
        .subject
        .as_deref()
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    LaunchOptions {
        initial_room: args.room.clone(),
        subject,
        from_chat: args.from_chat,
        initial_jwt,
        auto_nick_eligible: args.nick.is_none() && !has_persisted_nick,
        endpoints,
        mock_video_dir: args.mock_video_dir.clone(),
    }
}

/// Persists a validated CLI `--nick` override into `cfg` and `config.toml`.
fn apply_cli_nick_override(store: &ConfigStore, cfg: &mut MeetConfig, nick: Option<&DisplayName>) {
    if let Some(valid) = nick {
        valid.as_str().clone_into(&mut cfg.nick);
        save_if_overridden(true, || store.save_service_config(cfg));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clap::Parser;
    use kerm_core::KermPaths;
    use kerm_meet_rt::{DisplayName, RoomName};
    use kerm_tui::UiConfigStore;

    use super::{apply_cli_nick_override, build_config_store, resolve_log_override};
    use crate::{
        action::{Action, Effect, reduce},
        cli::Cli,
        config::{ConfigStore, MeetConfig},
        state::AppState,
    };

    #[test]
    fn invalid_nick_cli_override_fails_parse_and_preserves_saved_nickname()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let store = ConfigStore::from_paths(KermPaths::from_dir(tmp.path().to_path_buf(), false));

        // 1. Start from a saved config with a valid working nickname.
        let initial = MeetConfig {
            nick: "Alice".to_owned(),
            ..MeetConfig::default()
        };
        store.save_service_config(&initial)?;

        // 2. Invalid `--nick` overrides (control char, empty, whitespace, >64 chars) fail fast at CLI parse.
        let too_long = "a".repeat(65);
        for invalid_nick in ["bad\x07nick", "", "   ", too_long.as_str()] {
            assert!(
                Cli::try_parse_from(["kerm-meet", "standup", "--nick", invalid_nick]).is_err(),
                "expected CLI parser to reject invalid --nick {invalid_nick:?}"
            );
        }

        // 3. Restart without `--nick`: prior valid nickname must still be loaded and able to join.
        let reloaded = store.load_config();

        assert_eq!(reloaded.nick, "Alice");
        let mut state = AppState::new(
            kerm_tui::ThemePreset::default(),
            reloaded.nick,
            reloaded.recent_rooms,
        );
        let effects = reduce(&mut state, Action::JoinRequested("standup-dev".to_owned()));
        assert_eq!(
            effects,
            vec![Effect::Connect {
                generation: state.session_generation,
                room: RoomName::parse("standup-dev")?,
                nick: DisplayName::parse("Alice")?,
            }]
        );
        Ok(())
    }

    #[test]
    fn valid_nick_cli_override_parses_and_persists_trimmed_nickname()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let store = ConfigStore::from_paths(KermPaths::from_dir(tmp.path().to_path_buf(), false));

        let initial = MeetConfig {
            nick: "Alice".to_owned(),
            ..MeetConfig::default()
        };
        store.save_service_config(&initial)?;

        let args = Cli::try_parse_from(["kerm-meet", "--nick", "  Bob  "])?;
        assert_eq!(args.nick.as_ref().map(DisplayName::as_str), Some("Bob"));

        let mut cfg = store.load_config();
        apply_cli_nick_override(&store, &mut cfg, args.nick.as_ref());
        assert_eq!(cfg.nick, "Bob");

        let reloaded = store.load_config();
        assert_eq!(reloaded.nick, "Bob");
        Ok(())
    }

    #[test]
    fn cli_parses_leading_hyphen_subject_and_positional_room_after_double_dash()
    -> Result<(), Box<dyn std::error::Error>> {
        let args = Cli::try_parse_from([
            "kerm-meet",
            "--from-chat",
            "--subject=-ops",
            "--",
            "-1234567890",
        ])?;
        assert!(args.from_chat);
        assert_eq!(args.subject.as_deref(), Some("-ops"));
        assert_eq!(args.room.as_deref(), Some("-1234567890"));
        Ok(())
    }

    #[test]
    fn custom_config_dir_isolates_store_and_default_log_path()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = build_config_store(Some(dir.path()))?;

        assert_eq!(store.kerm_paths().config_dir(), dir.path());
        assert_eq!(store.themes_dir(), dir.path().join("themes"));
        assert_eq!(store.keymaps_dir(), dir.path().join("keymaps"));
        assert!(
            store
                .kerm_paths()
                .update_state_path()
                .starts_with(dir.path())
        );

        let cfg = MeetConfig {
            nick: "DemoUser".to_owned(),
            ..MeetConfig::default()
        };
        store.save_service_config(&cfg)?;
        assert!(dir.path().join("config.toml").exists());
        assert_eq!(store.load_config().nick, "DemoUser");

        let args = Cli::try_parse_from([
            "kerm-meet",
            "--config-dir",
            dir.path().to_string_lossy().as_ref(),
        ])?;
        assert_eq!(
            resolve_log_override(&args),
            Some(dir.path().join("kerm-meet.log"))
        );
        Ok(())
    }

    #[test]
    fn rejects_empty_config_dir() {
        assert!(build_config_store(Some(Path::new(""))).is_err());
    }
}
