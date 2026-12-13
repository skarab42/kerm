//! Application bootstrap wiring CLI arguments, suite config, logging, i18n, and the TEA runtime.

use clap::Parser;
use color_eyre::Result;
use kerm_meet_rt::DisplayName;
use kerm_tui::{ThemeRegistry, UiConfigStore, cli::save_if_overridden};
use tracing::info;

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

    let mut args = Cli::parse();
    let (_log_guard, log_path) = kerm_tui::logging::init(
        "kerm-meet",
        args.common.log_file.as_deref(),
        &args.common.log_level,
    )?;

    let store = ConfigStore::new();
    let theme_registry = ThemeRegistry::load_from_dir(&store.themes_dir());
    theme_registry.validate_cli_theme(&mut args.common.theme);
    let mut cfg = store.load_config();
    let ui_changed = cfg.ui.apply_cli_overrides(&args.common);
    if let Some(ui) = save_if_overridden(ui_changed, || {
        store.update_ui_preferences(|ui| {
            ui.apply_cli_overrides(&args.common);
        })
    }) {
        cfg.ui = ui;
    }
    apply_cli_nick_override(&store, &mut cfg, args.nick.as_ref());
    let locale = i18n::init(cfg.ui.lang.as_deref());
    let rt = tokio::runtime::Runtime::new()?;
    if args.common.update {
        rt.block_on(kerm_core::update::run_cli_update_printed(
            ("kerm-meet", env!("CARGO_PKG_VERSION")),
            &store.kerm_paths().update_state_path(),
            |k| rust_i18n::t!(k).into_owned(),
        ))?;
        return Ok(());
    }

    info!(
        version = env!("CARGO_PKG_VERSION"),
        locale,
        theme = ?cfg.ui.theme,
        keymap = ?cfg.ui.keymap,
        has_initial_room = args.room.is_some(),
        log_path = %log_path.display(),
        "starting kerm-meet"
    );

    rt.block_on(runtime::run(store, cfg, theme_registry, args.room))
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
    use clap::Parser;
    use kerm_core::KermPaths;
    use kerm_meet_rt::{DisplayName, RoomName};

    use super::apply_cli_nick_override;
    use crate::{
        action::{Action, Effect, reduce},
        cli::Cli,
        config::{ConfigStore, MeetConfig},
        state::AppState,
    };

    #[test]
    fn invalid_nick_cli_override_fails_parse_and_preserves_saved_nickname()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-meet-app-invalid-nick-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let store = ConfigStore::from_paths(KermPaths::from_dir(dir.clone(), false));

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
        std::fs::remove_dir_all(&dir)?;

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
        let dir = std::env::temp_dir().join(format!(
            "kerm-meet-app-valid-nick-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let store = ConfigStore::from_paths(KermPaths::from_dir(dir.clone(), false));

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
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(reloaded.nick, "Bob");
        Ok(())
    }
}
