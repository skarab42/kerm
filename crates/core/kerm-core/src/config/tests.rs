use super::{
    AuthBackend, AuthConfig, ENV_CACHE_DIR, ENV_CONFIG_DIR, ENV_DATA_DIR, KermPaths, UiConfig,
    UpdateCheckFrequency, merge_toml_section, parse_toml_section, replace_toml_subsection,
    write_toml_section,
};

#[test]
fn auth_and_ui_config_roundtrip_toml() -> Result<(), toml::de::Error> {
    let raw = r#"
backend = "auto"
"#;
    let auth: AuthConfig = toml::from_str(raw)?;
    assert_eq!(auth.backend, AuthBackend::Auto);

    let ui = UiConfig {
        theme: Some("laurent".to_owned()),
        lang: Some("fr".to_owned()),
        update_check: Some(UpdateCheckFrequency::Weekly),
        reduced_motion: Some(true),
        theme_auto: Some(false),
    };
    assert_eq!(ui.update_check_frequency(), UpdateCheckFrequency::Weekly);
    assert!(ui.reduced_motion_enabled());
    assert!(!ui.theme_auto_enabled());
    assert_eq!(
        UiConfig::default().update_check_frequency(),
        UpdateCheckFrequency::Daily
    );
    assert!(!UiConfig::default().reduced_motion_enabled());
    assert!(
        !UiConfig {
            reduced_motion: Some(false),
            ..UiConfig::default()
        }
        .reduced_motion_enabled()
    );
    let encoded = toml::to_string_pretty(&ui).unwrap_or_default();
    let decoded: UiConfig = toml::from_str(&encoded)?;
    assert_eq!(decoded, ui);

    let default_encoded = toml::to_string_pretty(&UiConfig::default()).unwrap_or_default();
    assert!(!default_encoded.contains("reduced_motion"));
    assert!(!default_encoded.contains("theme_auto"));

    let paths = KermPaths::from_dir(std::path::PathBuf::from("/tmp/kerm-test"), false);
    assert_eq!(paths.cache_dir(), std::path::Path::new("/tmp/kerm-test"));
    assert_eq!(
        paths.themes_dir(),
        std::path::PathBuf::from("/tmp/kerm-test/themes")
    );
    assert_eq!(
        paths.update_state_path(),
        std::path::PathBuf::from("/tmp/kerm-test/update-state.json")
    );
    Ok(())
}

#[test]
fn ui_config_theme_auto_enabled_and_toml_roundtrip() -> Result<(), toml::de::Error> {
    assert!(UiConfig::default().theme_auto_enabled());
    assert!(
        UiConfig {
            theme_auto: Some(true),
            ..UiConfig::default()
        }
        .theme_auto_enabled()
    );
    assert!(
        !UiConfig {
            theme_auto: Some(false),
            ..UiConfig::default()
        }
        .theme_auto_enabled()
    );

    let auto_omitted: UiConfig = toml::from_str("theme = \"kerm\"\n")?;
    assert!(auto_omitted.theme_auto_enabled());
    let auto_false: UiConfig = toml::from_str("theme_auto = false\n")?;
    assert!(!auto_false.theme_auto_enabled());
    let auto_true: UiConfig = toml::from_str("theme_auto = true\n")?;
    assert!(auto_true.theme_auto_enabled());
    Ok(())
}

#[test]
fn load_toml_table_returns_empty_when_missing_and_errors_on_malformed_toml()
-> Result<(), crate::CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);

    assert!(paths.load_toml_table()?.is_empty());

    std::fs::write(paths.config_path(), "[ui\ntheme = \"kerm\"\n")?;
    assert!(matches!(
        paths.load_toml_table(),
        Err(crate::CoreError::TomlDeserialize(_))
    ));

    Ok(())
}

#[test]
fn parse_toml_section_handles_valid_missing_and_malformed_sections() {
    let mut table = toml::Table::new();
    let mut ui = toml::Table::new();
    ui.insert(
        "theme".to_owned(),
        toml::Value::String("tokyo-night".to_owned()),
    );
    ui.insert("lang".to_owned(), toml::Value::String("fr".to_owned()));
    table.insert("ui".to_owned(), toml::Value::Table(ui));
    table.insert(
        "auth".to_owned(),
        toml::Value::String("not-a-table".to_owned()),
    );

    let parsed_ui: UiConfig = parse_toml_section(&table, "ui");
    assert_eq!(
        parsed_ui,
        UiConfig {
            theme: Some("tokyo-night".to_owned()),
            lang: Some("fr".to_owned()),
            update_check: None,
            reduced_motion: None,
            theme_auto: None,
        }
    );

    let missing: UiConfig = parse_toml_section(&table, "missing");
    assert_eq!(missing, UiConfig::default());

    let malformed_auth: AuthConfig = parse_toml_section(&table, "auth");
    assert_eq!(malformed_auth, AuthConfig::default());
}

#[test]
fn load_config_table_or_default_falls_back_on_missing_or_malformed_toml()
-> Result<(), crate::CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), false);

    assert!(paths.load_config_table_or_default().is_empty());

    std::fs::write(paths.config_path(), "[ui\ntheme = \"kerm\"\n")?;
    assert!(paths.load_config_table_or_default().is_empty());

    std::fs::write(paths.config_path(), "[ui]\ntheme = \"laurent\"\n")?;
    let loaded = paths.load_config_table_or_default();
    let ui: UiConfig = parse_toml_section(&loaded, "ui");
    assert_eq!(ui.theme.as_deref(), Some("laurent"));

    Ok(())
}

#[test]
fn write_toml_section_roundtrips_and_preserves_unrelated_sections() -> Result<(), crate::CoreError>
{
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), false);

    let mut initial = toml::Table::new();
    let unrelated = toml::Table::from_iter([("flag".to_owned(), toml::Value::Boolean(true))]);
    initial.insert("other".to_owned(), toml::Value::Table(unrelated));
    let initial_ui = UiConfig {
        theme: Some("kerm".to_owned()),
        lang: Some("en".to_owned()),
        update_check: None,
        reduced_motion: None,
        theme_auto: None,
    };
    write_toml_section(&mut initial, "ui", &initial_ui)?;
    paths.save_toml_table(&initial)?;

    let mut table = paths.load_toml_table()?;
    let updated_ui = UiConfig {
        theme: Some("tokyo-night".to_owned()),
        lang: None,
        update_check: Some(UpdateCheckFrequency::Off),
        reduced_motion: Some(true),
        theme_auto: Some(false),
    };
    let auth_cfg = AuthConfig {
        backend: AuthBackend::Auto,
    };
    write_toml_section(&mut table, "ui", &updated_ui)?;
    write_toml_section(&mut table, "auth", &auth_cfg)?;
    paths.save_toml_table(&table)?;

    let reloaded = paths.load_toml_table()?;
    assert_eq!(parse_toml_section::<UiConfig>(&reloaded, "ui"), updated_ui);
    assert_eq!(
        parse_toml_section::<AuthConfig>(&reloaded, "auth"),
        auth_cfg
    );
    assert_eq!(
        reloaded
            .get("other")
            .and_then(|v| v.get("flag"))
            .and_then(toml::Value::as_bool),
        Some(true)
    );

    Ok(())
}

#[test]
fn merge_toml_section_preserves_unknown_keys_and_nested_subtables() -> Result<(), crate::CoreError>
{
    let mut table: toml::Table = toml::from_str(
        "[ui]\ntheme = \"kerm\"\nfuture_flag = true\n[ui.experimental]\nkeep_me = 42\noverride_me = \"old\"\n",
    )?;
    let exp_patch = toml::Table::from_iter([(
        "override_me".to_owned(),
        toml::Value::String("new".to_owned()),
    )]);
    let update = toml::Table::from_iter([
        ("theme".to_owned(), "tokyo-night".into()),
        ("experimental".to_owned(), toml::Value::Table(exp_patch)),
    ]);
    merge_toml_section(&mut table, "ui", &update)?;

    let ui = table.get("ui").and_then(toml::Value::as_table);
    assert_eq!(
        ui.and_then(|t| t.get("theme"))
            .and_then(toml::Value::as_str),
        Some("tokyo-night")
    );
    assert_eq!(
        ui.and_then(|t| t.get("future_flag"))
            .and_then(toml::Value::as_bool),
        Some(true)
    );
    let exp = ui
        .and_then(|t| t.get("experimental"))
        .and_then(toml::Value::as_table);
    assert_eq!(
        exp.and_then(|t| t.get("keep_me"))
            .and_then(toml::Value::as_integer),
        Some(42)
    );
    assert_eq!(
        exp.and_then(|t| t.get("override_me"))
            .and_then(toml::Value::as_str),
        Some("new")
    );

    merge_toml_section(
        &mut table,
        "auth",
        &AuthConfig {
            backend: AuthBackend::Env,
        },
    )?;
    assert_eq!(
        parse_toml_section::<AuthConfig>(&table, "auth").backend,
        AuthBackend::Env
    );
    Ok(())
}

#[test]
fn replace_toml_subsection_replaces_and_removes_preserving_siblings() -> Result<(), crate::CoreError>
{
    let mut table: toml::Table = toml::from_str(
        "[other]\nkeep = true\n[chat]\nunknown = \"stay\"\n[chat.drafts]\nold = \"a\"\n",
    )?;

    let replacement = toml::Table::from_iter([("new".to_owned(), toml::Value::String("b".into()))]);
    replace_toml_subsection(&mut table, "chat", "drafts", Some(&replacement))?;
    assert_eq!(
        table
            .get("other")
            .and_then(|v| v.get("keep"))
            .and_then(toml::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        table
            .get("chat")
            .and_then(|v| v.get("unknown"))
            .and_then(toml::Value::as_str),
        Some("stay")
    );
    let drafts = table
        .get("chat")
        .and_then(|v| v.get("drafts"))
        .and_then(toml::Value::as_table);
    assert_eq!(drafts.and_then(|t| t.get("old")), None);
    assert_eq!(
        drafts
            .and_then(|t| t.get("new"))
            .and_then(toml::Value::as_str),
        Some("b")
    );

    replace_toml_subsection::<toml::Table>(&mut table, "chat", "drafts", None)?;
    assert!(table.contains_key("chat"));
    assert_eq!(table.get("chat").and_then(|v| v.get("drafts")), None);
    assert_eq!(
        table
            .get("chat")
            .and_then(|v| v.get("unknown"))
            .and_then(toml::Value::as_str),
        Some("stay")
    );
    Ok(())
}

#[test]
fn replace_toml_subsection_prunes_empty_parent_overwrites_scalar_and_preserves_on_error()
-> Result<(), crate::CoreError> {
    struct FailingSerialize;
    impl serde::Serialize for FailingSerialize {
        fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("forced serialize failure"))
        }
    }

    let mut table = toml::Table::new();
    let only_sub = toml::Table::from_iter([("k".to_owned(), toml::Value::Integer(1))]);
    replace_toml_subsection(&mut table, "solo", "sub", Some(&only_sub))?;
    assert!(table.contains_key("solo"));
    replace_toml_subsection::<toml::Table>(&mut table, "solo", "sub", None)?;
    assert!(!table.contains_key("solo"));

    table.insert(
        "scalar_parent".to_owned(),
        toml::Value::String("not-a-table".to_owned()),
    );
    replace_toml_subsection(&mut table, "scalar_parent", "sub", Some(&only_sub))?;
    assert_eq!(
        table
            .get("scalar_parent")
            .and_then(|v| v.get("sub"))
            .and_then(|v| v.get("k"))
            .and_then(toml::Value::as_integer),
        Some(1)
    );

    let snapshot = table.clone();
    let err = replace_toml_subsection(&mut table, "chat", "bad", Some(&FailingSerialize));
    assert!(matches!(err, Err(crate::CoreError::TomlSerialize(_))));
    assert_eq!(table, snapshot);

    Ok(())
}

#[test]
fn command_history_roundtrips_and_filters_non_commands() -> Result<(), crate::CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);

    assert_eq!(paths.load_command_history("chat"), Vec::<String>::new());

    let commands = vec![
        "/help".to_owned(),
        "  /theme tokyo  ".to_owned(),
        "plain text".to_owned(),
        "//escaped".to_owned(),
        "/quit".to_owned(),
    ];
    paths.save_command_history("chat", &commands)?;
    assert_eq!(
        paths.load_command_history("chat"),
        vec!["/help", "/theme tokyo", "/quit"]
    );

    std::fs::write(
        paths.history_path("chat"),
        "\n  /join general  \nnot a command\n//double-slash\n/me waves\n",
    )?;
    assert_eq!(
        paths.load_command_history("chat"),
        vec!["/join general", "/me waves"]
    );

    paths.save_command_history("chat", &[])?;
    assert_eq!(paths.load_command_history("chat"), Vec::<String>::new());

    Ok(())
}

#[test]
fn save_command_history_noops_when_secret_persistence_disabled() -> Result<(), crate::CoreError> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("nested");
    let paths = KermPaths::from_dir(dir.clone(), false);

    paths.save_command_history("chat", &["/help".to_owned()])?;
    assert!(!paths.history_path("chat").exists());
    assert!(!dir.exists());
    Ok(())
}

#[test]
fn save_command_history_filters_multiline_and_cr_entries() -> Result<(), crate::CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);

    let commands = vec![
        "/help".to_owned(),
        "/cmd\nline2".to_owned(),
        "/cmd\rline2".to_owned(),
        "/quit".to_owned(),
    ];
    paths.save_command_history("chat", &commands)?;
    assert_eq!(paths.load_command_history("chat"), vec!["/help", "/quit"]);

    Ok(())
}

#[test]
fn resolve_honors_non_empty_config_data_and_cache_dir_env_overrides() {
    let base = std::env::temp_dir();
    let cfg = base.join("kerm-env-cfg");
    let data = base.join("kerm-env-data");
    let cache = base.join("kerm-env-cache");
    let cfg_str = cfg.to_string_lossy().into_owned();
    let data_str = data.to_string_lossy().into_owned();
    let cache_str = cache.to_string_lossy().into_owned();

    let all = KermPaths::resolve_with_env(|key| match key {
        ENV_CONFIG_DIR => Some(format!("  {cfg_str}  ")),
        ENV_DATA_DIR => Some(data_str.clone()),
        ENV_CACHE_DIR => Some(format!("  {cache_str}  ")),
        _ => None,
    });
    assert_eq!(all.config_dir(), cfg.as_path());
    assert_eq!(all.data_dir(), data.as_path());
    assert_eq!(all.cache_dir(), cache.as_path());
    assert!(all.allow_secret_persistence());

    let defaults = KermPaths::resolve_with_env(|_| None);
    let blank = KermPaths::resolve_with_env(|key| match key {
        ENV_CONFIG_DIR => Some("   ".to_owned()),
        ENV_DATA_DIR | ENV_CACHE_DIR => Some(String::new()),
        _ => None,
    });
    assert_eq!(blank, defaults);

    let config_only = KermPaths::resolve_with_env(|key| match key {
        ENV_CONFIG_DIR => Some(cfg_str.clone()),
        _ => None,
    });
    assert_eq!(config_only.config_dir(), cfg.as_path());
    assert_eq!(config_only.data_dir(), defaults.data_dir());
    assert_eq!(config_only.cache_dir(), defaults.cache_dir());
}
