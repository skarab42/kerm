//! Shared CLI flags and `[ui]` configuration preferences for `kerm` TUI applications.

use std::{fmt::Display, path::PathBuf};

use kerm_core::{
    CoreError, KermPaths, SECTION_UI, UiConfig, UpdateCheckFrequency, merge_toml_section,
    parse_toml_section,
};
use tracing::warn;

use crate::presets::ThemePreset;

/// Shared command-line options common to all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct CommonCliArgs {
    /// UI color theme name — built-in or custom `.toml` stem (overrides saved `config.toml`).
    #[arg(long)]
    pub theme: Option<String>,

    /// Keybinding preset or custom `.toml` stem (overrides saved `config.toml`).
    #[arg(long)]
    pub keymap: Option<String>,

    /// Override auto-detected UI language (`en` or `fr`).
    #[arg(long)]
    pub lang: Option<String>,

    /// Override debug log file path (defaults to OS local data directory).
    #[arg(long)]
    pub log_file: Option<PathBuf>,

    /// Tracing log level (`error`, `warn`, `info`, `debug`).
    #[arg(long, default_value = "info")]
    pub log_level: String,

    /// Check for updates and install the latest release if available, then exit.
    #[arg(long)]
    pub update: bool,
}

/// Resolved `[ui]` preferences shared across all `kerm` applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiPreferences {
    /// Selected UI theme name (built-in preset or custom `.toml` stem).
    pub theme: String,
    /// Optional preferred UI locale (`en` or `fr`).
    pub lang: Option<String>,
    /// Automatic background update check cadence (defaults to [`UpdateCheckFrequency::Daily`]).
    pub update_check: UpdateCheckFrequency,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: ThemePreset::default().as_str().to_owned(),
            lang: None,
            update_check: UpdateCheckFrequency::Daily,
        }
    }
}

fn normalize_pref_name(raw: &str) -> Option<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    (!normalized.is_empty()).then_some(normalized)
}

impl UiPreferences {
    /// Loads `[ui]` preferences from a parsed `config.toml` table, falling back to defaults.
    #[must_use]
    pub fn load_from_table(table: &toml::Table) -> Self {
        let ui: UiConfig = parse_toml_section(table, SECTION_UI);
        let update_check = ui.update_check_frequency();
        Self {
            theme: ui
                .theme
                .as_deref()
                .and_then(normalize_pref_name)
                .unwrap_or_else(|| ThemePreset::default().as_str().to_owned()),
            lang: ui.lang,
            update_check,
        }
    }

    /// Merges `[ui]` preferences into `table`, preserving unknown `[ui]` keys and unrelated sections.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::TomlSerialize`] if serialization fails.
    pub fn write_to_table(&self, table: &mut toml::Table) -> Result<(), CoreError> {
        let ui = UiConfig {
            theme: Some(self.theme.clone()),
            lang: self.lang.clone(),
            update_check: Some(self.update_check),
        };
        merge_toml_section(table, SECTION_UI, &ui)
    }

    /// Loads the current `[ui]` section from `paths`, applies `mutate`, and persists only `[ui]`
    /// back to `config.toml`, leaving all unrelated sections untouched.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if reading, parsing, serializing, or writing `config.toml` fails
    /// (including refusing to overwrite malformed TOML).
    pub fn update_in_config(
        paths: &KermPaths,
        mutate: impl FnOnce(&mut Self),
    ) -> Result<Self, CoreError> {
        paths.update_toml_section(Self::load_from_table, mutate, Self::write_to_table)
    }

    /// Applies CLI `--theme` and `--lang` overrides in place, returning `true` if any override
    /// was provided.
    pub fn apply_cli_overrides(&mut self, cli: &CommonCliArgs) -> bool {
        let theme_override = cli.theme.as_deref().and_then(normalize_pref_name);
        let mut changed = theme_override.is_some();
        if let Some(theme) = theme_override {
            self.theme = theme;
        }
        if let Some(lang) = &cli.lang {
            self.lang = Some(lang.clone());
            changed = true;
        }
        changed
    }
}

/// Shared `[ui]` preference persistence for any service config store backed by [`KermPaths`].
pub trait UiConfigStore {
    /// Returns the underlying `kerm` configuration paths.
    fn kerm_paths(&self) -> &KermPaths;

    /// Loads the current `[ui]` section from disk, applies `mutate`, and persists only `[ui]`,
    /// leaving all unrelated `[ui]` fields and service sections untouched.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if reading, parsing, serializing, or writing `config.toml` fails.
    fn update_ui_preferences(
        &self,
        mutate: impl FnOnce(&mut UiPreferences),
    ) -> Result<UiPreferences, CoreError> {
        UiPreferences::update_in_config(self.kerm_paths(), mutate)
    }
}

/// Persists CLI config overrides via `save` when `changed` is `true`, logging a warning on error.
pub fn save_if_overridden<T, E: Display>(
    changed: bool,
    save: impl FnOnce() -> Result<T, E>,
) -> Option<T> {
    if !changed {
        return None;
    }
    match save() {
        Ok(value) => Some(value),
        Err(err) => {
            warn!(error = %err, "failed to persist CLI overrides to config.toml");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use kerm_core::{CoreError, KermPaths, SECTION_UI, UpdateCheckFrequency};

    use super::{CommonCliArgs, UiPreferences};

    fn empty_cli() -> CommonCliArgs {
        CommonCliArgs {
            theme: None,
            keymap: None,
            lang: None,
            log_file: None,
            log_level: "info".to_owned(),
            update: false,
        }
    }

    #[test]
    fn ui_preferences_roundtrip_preserves_other_sections_and_handles_unknown_theme()
    -> Result<(), CoreError> {
        let mut table = toml::Table::new();
        assert_eq!(
            UiPreferences::load_from_table(&table),
            UiPreferences::default()
        );

        table.insert(
            "chat".to_owned(),
            toml::Value::Table(toml::Table::from_iter([(
                "workspace".to_owned(),
                toml::Value::String("acme".to_owned()),
            )])),
        );

        let prefs = UiPreferences {
            theme: "laurent".to_owned(),
            lang: Some("fr".to_owned()),
            update_check: UpdateCheckFrequency::Weekly,
        };
        prefs.write_to_table(&mut table)?;

        assert_eq!(UiPreferences::load_from_table(&table), prefs);
        assert!(table.contains_key("chat"));
        Ok(())
    }

    #[test]
    fn ui_preferences_normalizes_custom_and_blank_theme_and_preserves_unknown_keys()
    -> Result<(), CoreError> {
        let mut table = toml::Table::new();
        let mut custom_ui = toml::Table::new();
        custom_ui.insert(
            "theme".to_owned(),
            toml::Value::String("  My-Custom  ".to_owned()),
        );
        custom_ui.insert("lang".to_owned(), toml::Value::String("en".to_owned()));
        custom_ui.insert("extra".to_owned(), toml::Value::Boolean(true));
        table.insert(SECTION_UI.to_owned(), toml::Value::Table(custom_ui));
        let loaded = UiPreferences::load_from_table(&table);
        assert_eq!(
            loaded,
            UiPreferences {
                theme: "my-custom".to_owned(),
                lang: Some("en".to_owned()),
                update_check: UpdateCheckFrequency::Daily,
            }
        );
        loaded.write_to_table(&mut table)?;
        assert_eq!(
            table
                .get(SECTION_UI)
                .and_then(|v| v.get("extra"))
                .and_then(toml::Value::as_bool),
            Some(true)
        );

        let mut blank_ui = toml::Table::new();
        blank_ui.insert("theme".to_owned(), toml::Value::String("   ".to_owned()));
        table.insert(SECTION_UI.to_owned(), toml::Value::Table(blank_ui));
        let loaded_blank = UiPreferences::load_from_table(&table);
        assert_eq!(loaded_blank.theme, "charm");
        Ok(())
    }

    #[test]
    fn apply_cli_overrides_updates_only_specified_fields() {
        let mut prefs = UiPreferences {
            theme: "charm".to_owned(),
            lang: Some("en".to_owned()),
            update_check: UpdateCheckFrequency::Daily,
        };

        assert!(!prefs.apply_cli_overrides(&empty_cli()));
        assert_eq!(prefs.theme, "charm");
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        let theme_only = CommonCliArgs {
            theme: Some("  Nord-Dark  ".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&theme_only));
        assert_eq!(prefs.theme, "nord-dark");
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        let lang_only = CommonCliArgs {
            lang: Some("fr".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&lang_only));
        assert_eq!(prefs.theme, "nord-dark");
        assert_eq!(prefs.lang.as_deref(), Some("fr"));

        let all = CommonCliArgs {
            theme: Some("light".to_owned()),
            lang: Some("en".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&all));
        assert_eq!(prefs.theme, "light");
        assert_eq!(prefs.lang.as_deref(), Some("en"));
    }

    #[test]
    fn update_in_config_preserves_other_ui_fields_and_sections_and_refuses_malformed_toml()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("kerm-tui-ui-update-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);

        let mut initial = toml::Table::new();
        let mut chat = toml::Table::new();
        chat.insert(
            "workspace".to_owned(),
            toml::Value::String("acme".to_owned()),
        );
        initial.insert("chat".to_owned(), toml::Value::Table(chat));
        UiPreferences {
            theme: "tokyo".to_owned(),
            lang: Some("fr".to_owned()),
            update_check: UpdateCheckFrequency::Startup,
        }
        .write_to_table(&mut initial)?;
        paths.save_toml_table(&initial)?;

        let updated = UiPreferences::update_in_config(&paths, |ui| {
            ui.update_check = UpdateCheckFrequency::Weekly;
        })?;
        assert_eq!(
            updated,
            UiPreferences {
                theme: "tokyo".to_owned(),
                lang: Some("fr".to_owned()),
                update_check: UpdateCheckFrequency::Weekly,
            }
        );

        let raw = paths.load_toml_table()?;
        assert_eq!(UiPreferences::load_from_table(&raw), updated);
        assert!(raw.contains_key("chat"));

        let broken = "[chat]\nworkspace = \"acme\"\n[ui\ntheme = \"tokyo\"\n";
        std::fs::write(paths.config_path(), broken)?;
        assert!(
            UiPreferences::update_in_config(&paths, |ui| ui.theme = "light".to_owned()).is_err()
        );
        assert_eq!(std::fs::read_to_string(paths.config_path())?, broken);

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
