use kerm_app::{UiConfigStore, UiPreferences};
use kerm_core::{AuthBackend, AuthConfig, KermPaths, SECTION_AUTH, write_toml_section};
use tempfile::TempDir;

use super::{ConfigStore, NotificationConfig, NotifyMode, UserConfig};

fn test_store() -> Result<(TempDir, KermPaths, ConfigStore), std::io::Error> {
    let dir = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(dir.path().to_path_buf(), false);
    Ok((dir, paths.clone(), ConfigStore::from_paths(paths)))
}

#[test]
fn hierarchical_config_roundtrips_and_preserves_other_services()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;

    let mut initial = toml::Table::new();
    let mut meet = toml::Table::new();
    meet.insert("default_calendar_id".to_owned(), toml::Value::Integer(42));
    initial.insert("meet".to_owned(), toml::Value::Table(meet));
    write_toml_section(
        &mut initial,
        SECTION_AUTH,
        &AuthConfig {
            backend: AuthBackend::Env,
        },
    )?;
    paths.save_toml_table(&initial)?;
    let expected_ui = UiPreferences {
        theme: "laurent".to_owned(),
        lang: Some("fr".to_owned()),
        ..UiPreferences::default()
    };
    store.update_ui_preferences(|ui| *ui = expected_ui.clone())?;

    let cfg = UserConfig {
        ui: expected_ui,
        auth: AuthConfig {
            backend: AuthBackend::Env,
        },
        workspace: Some("acme".to_owned()),
        hide_muted: true,
        code_line_numbers: false,
        notifications: NotificationConfig {
            mode: NotifyMode::Mentions,
            desktop: true,
            bell: true,
            title_badge: false,
            preview: false,
        },
    };
    store.save_service_config(&cfg)?;

    let decoded = store.load_config();
    assert_eq!(decoded, cfg);

    let raw_table = paths.load_toml_table()?;
    assert!(raw_table.contains_key("meet"));

    Ok(())
}

#[test]
fn config_writes_refuse_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;
    let original = "[meet]\nnick = \"Alice\"\n[chat\nbroken = true\n";
    std::fs::write(paths.config_path(), original)?;
    assert!(store.save_service_config(&UserConfig::default()).is_err());
    assert!(
        store
            .update_ui_preferences(|ui| ui.theme = "tokyo-night".to_owned())
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

    Ok(())
}

#[test]
fn saving_chat_settings_preserves_concurrent_ui_theme_change()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;

    // 1. Chat loads initial config (default theme = Kerm).
    let mut chat_cfg = store.load_config();
    assert_eq!(chat_cfg.ui.theme, "kerm");

    // 2. Another app (e.g. kerm-meet) persists a theme change to [ui] in the same config.toml.
    UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo-night".to_owned())?;

    // 3. Chat saves a service-only setting from its earlier loaded UserConfig.
    chat_cfg.hide_muted = true;
    store.save_service_config(&chat_cfg)?;

    // 4. Reloading config.toml must preserve both the external theme change and Chat's setting.
    let reloaded = store.load_config();
    assert_eq!(reloaded.ui.theme, "tokyo-night");
    assert!(reloaded.hide_muted);
    Ok(())
}

#[test]
fn updating_update_check_preserves_concurrent_ui_theme_change()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;

    // Meet persists theme = "tokyo-night".
    UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo-night".to_owned())?;

    // Chat updates update_check = Weekly via update_ui_preferences.
    let updated = store.update_ui_preferences(|ui| {
        ui.update_check = kerm_core::UpdateCheckFrequency::Weekly;
    })?;
    assert_eq!(updated.theme, "tokyo-night");
    assert_eq!(
        updated.update_check,
        kerm_core::UpdateCheckFrequency::Weekly
    );

    let reloaded = store.load_config();
    assert_eq!(reloaded.ui.theme, "tokyo-night");
    assert_eq!(
        reloaded.ui.update_check,
        kerm_core::UpdateCheckFrequency::Weekly
    );
    Ok(())
}

#[test]
fn default_notifications_are_omitted_from_serialized_config()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;
    store.save_service_config(&UserConfig::default())?;
    let raw = std::fs::read_to_string(paths.config_path())?;
    assert!(!raw.contains("notifications"));
    assert_eq!(
        store.load_config().notifications,
        NotificationConfig::default()
    );
    Ok(())
}

#[test]
fn save_auth_backend_updates_auth_section_preserving_other_sections()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, _paths, store) = test_store()?;
    let cfg = UserConfig {
        workspace: Some("acme".to_owned()),
        ..UserConfig::default()
    };
    store.save_service_config(&cfg)?;
    store.save_auth_backend(AuthBackend::Env)?;
    assert_eq!(store.load_config().auth.backend, AuthBackend::Env);

    store.save_auth_backend(AuthBackend::Auto)?;
    let reloaded = store.load_config();
    assert_eq!(reloaded.auth.backend, AuthBackend::Auto);
    assert_eq!(reloaded.workspace.as_deref(), Some("acme"));
    Ok(())
}

#[test]
fn notify_mode_as_str_matches_canonical_values() {
    assert_eq!(NotifyMode::Off.as_str(), "off");
    assert_eq!(NotifyMode::Mentions.as_str(), "mentions");
    assert_eq!(NotifyMode::All.as_str(), "all");
}

#[test]
fn update_notifications_roundtrips_resets_defaults_and_preserves_other_sections()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;
    let seed = concat!(
        "[ui]\ntheme = \"tokyo-night\"\nlang = \"fr\"\n\n",
        "[other]\nscale = 1.15\n\n",
        "[custom]\nwidth = 280.0\n\n",
        "[meet]\nnick = \"Alice\"\n\n",
        "[chat]\nworkspace = \"acme\"\nhide_muted = true\ncustom_flag = \"keep\"\n"
    );
    std::fs::write(paths.config_path(), seed)?;

    let updated = store.update_notifications(|cfg| {
        cfg.mode = NotifyMode::All;
        cfg.desktop = false;
        cfg.bell = true;
        cfg.preview = false;
        cfg.title_badge = false;
    })?;
    assert_eq!(store.load_config().notifications, updated);

    // Reset one field back to default while keeping others non-default.
    store.update_notifications(|cfg| {
        cfg.bell = false;
        cfg.desktop = true;
    })?;
    let partial = store.load_config().notifications;
    assert_eq!(partial.mode, NotifyMode::All);
    assert!(partial.desktop);
    assert!(!partial.bell);
    assert!(!partial.preview);
    assert!(!partial.title_badge);

    // Reset everything back to defaults: stale [chat.notifications] keys must be removed.
    store.update_notifications(|cfg| *cfg = NotificationConfig::default())?;
    let reloaded = store.load_config();
    assert_eq!(reloaded.notifications, NotificationConfig::default());
    assert_eq!(reloaded.ui.theme, "tokyo-night");
    assert_eq!(reloaded.ui.lang.as_deref(), Some("fr"));
    assert_eq!(reloaded.workspace.as_deref(), Some("acme"));
    assert!(reloaded.hide_muted);

    let raw_table = paths.load_toml_table()?;
    assert!(raw_table.contains_key("other"));
    assert!(raw_table.contains_key("custom"));
    assert!(raw_table.contains_key("meet"));
    let chat_table = raw_table
        .get("chat")
        .and_then(toml::Value::as_table)
        .ok_or("missing [chat] table")?;
    assert!(!chat_table.contains_key("notifications"));
    assert_eq!(
        chat_table.get("custom_flag").and_then(toml::Value::as_str),
        Some("keep")
    );
    Ok(())
}

#[test]
fn code_line_numbers_defaults_to_true_omitted_on_save_and_roundtrips_false()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths, store) = test_store()?;
    assert!(UserConfig::default().code_line_numbers);
    assert!(store.load_config().code_line_numbers);

    // Default (true) is omitted from serialized config.toml.
    store.save_service_config(&UserConfig::default())?;
    let raw_default = std::fs::read_to_string(paths.config_path())?;
    assert!(!raw_default.contains("code_line_numbers"));

    // Explicit false round-trips alongside hide_muted.
    let cfg = UserConfig {
        hide_muted: true,
        code_line_numbers: false,
        ..UserConfig::default()
    };
    store.save_service_config(&cfg)?;
    let raw_false = std::fs::read_to_string(paths.config_path())?;
    assert!(raw_false.contains("code_line_numbers = false"));
    let reloaded = store.load_config();
    assert!(!reloaded.code_line_numbers);
    assert!(reloaded.hide_muted);
    Ok(())
}

#[test]
fn isolated_config_store_never_touches_keyring_even_with_keyring_or_auto_backend()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(dir.path().to_path_buf(), true);
    let store = ConfigStore::isolated(paths.clone());

    // Even when config.toml requests Keyring or Auto, isolated store writes/clears only .env.
    store.save_auth_backend(AuthBackend::Keyring)?;
    let token = kerm_core::BearerToken::parse("isolated-chat-token")?;
    store.save_token_with_backend(AuthBackend::Keyring, &token)?;
    assert!(
        std::fs::read_to_string(paths.env_path())?.contains("KERM_API_TOKEN=isolated-chat-token")
    );

    store.save_auth_backend(AuthBackend::Auto)?;
    let report = store.clear_token()?;
    assert!(!report.cleared_keyring);
    assert!(report.cleared_env_file);
    assert!(!paths.env_path().exists());

    Ok(())
}
