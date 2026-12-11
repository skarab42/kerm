//! Shared CLI flags and `[ui]` configuration preferences for `kerm` TUI applications.

use std::{fmt::Display, path::PathBuf};

use kerm_core::{CoreError, SECTION_UI, UiConfig, parse_toml_section, write_toml_section};
use tracing::warn;

use crate::ThemePreset;

/// Shared command-line options common to all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct CommonCliArgs {
    /// Built-in UI color theme (overrides saved `config.toml`).
    #[arg(long, value_enum)]
    pub theme: Option<ThemePreset>,

    /// Override auto-detected UI language (`en` or `fr`).
    #[arg(long)]
    pub lang: Option<String>,

    /// Override debug log file path (defaults to OS local data directory).
    #[arg(long)]
    pub log_file: Option<PathBuf>,

    /// Tracing log level (`error`, `warn`, `info`, `debug`).
    #[arg(long, default_value = "info")]
    pub log_level: String,
}

/// Resolved `[ui]` preferences shared across all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiPreferences {
    /// Selected built-in UI theme.
    pub theme: ThemePreset,
    /// Optional preferred UI locale (`en` or `fr`).
    pub lang: Option<String>,
    /// Whether terminal mouse capture is enabled on startup (defaults to `true`).
    pub mouse_capture: bool,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: ThemePreset::default(),
            lang: None,
            mouse_capture: true,
        }
    }
}

impl UiPreferences {
    /// Loads `[ui]` preferences from a parsed `config.toml` table, falling back to defaults.
    #[must_use]
    pub fn load_from_table(table: &toml::Table) -> Self {
        let ui: UiConfig = parse_toml_section(table, SECTION_UI);
        let mouse_capture = ui.mouse_enabled();
        Self {
            theme: ui
                .theme
                .as_deref()
                .and_then(ThemePreset::parse_name)
                .unwrap_or_default(),
            lang: ui.lang,
            mouse_capture,
        }
    }

    /// Serializes `[ui]` preferences into `table`, leaving unrelated sections intact.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::TomlSerialize`] if serialization fails.
    pub fn write_to_table(&self, table: &mut toml::Table) -> Result<(), CoreError> {
        let ui = UiConfig {
            theme: Some(self.theme.as_str().to_owned()),
            lang: self.lang.clone(),
            mouse: Some(self.mouse_capture),
        };
        write_toml_section(table, SECTION_UI, &ui)
    }

    /// Applies CLI `--theme` and `--lang` overrides in place, returning `true` if any override
    /// was provided.
    pub fn apply_cli_overrides(&mut self, cli: &CommonCliArgs) -> bool {
        let mut changed = cli.theme.is_some();
        if let Some(theme) = cli.theme {
            self.theme = theme;
        }
        if let Some(lang) = &cli.lang {
            self.lang = Some(lang.clone());
            changed = true;
        }
        changed
    }
}

/// Persists CLI config overrides via `save` when `changed` is `true`, logging a warning on error.
pub fn save_if_overridden<E: Display>(changed: bool, save: impl FnOnce() -> Result<(), E>) {
    if changed && let Err(err) = save() {
        warn!(error = %err, "failed to persist CLI overrides to config.toml");
    }
}

#[cfg(test)]
mod tests {
    use kerm_core::{CoreError, SECTION_UI};

    use super::{CommonCliArgs, UiPreferences};
    use crate::ThemePreset;

    fn empty_cli() -> CommonCliArgs {
        CommonCliArgs {
            theme: None,
            lang: None,
            log_file: None,
            log_level: "info".to_owned(),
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
            theme: ThemePreset::Laurent,
            lang: Some("fr".to_owned()),
            mouse_capture: false,
        };
        prefs.write_to_table(&mut table)?;

        assert_eq!(UiPreferences::load_from_table(&table), prefs);
        assert!(table.contains_key("chat"));

        // Unknown theme names fall back to the default preset while keeping lang and default mouse.
        let mut bad_ui = toml::Table::new();
        bad_ui.insert(
            "theme".to_owned(),
            toml::Value::String("nonexistent".to_owned()),
        );
        bad_ui.insert("lang".to_owned(), toml::Value::String("en".to_owned()));
        table.insert(SECTION_UI.to_owned(), toml::Value::Table(bad_ui));
        assert_eq!(
            UiPreferences::load_from_table(&table),
            UiPreferences {
                theme: ThemePreset::default(),
                lang: Some("en".to_owned()),
                mouse_capture: true,
            }
        );

        Ok(())
    }

    #[test]
    fn apply_cli_overrides_updates_only_specified_fields() {
        let mut prefs = UiPreferences {
            theme: ThemePreset::Charm,
            lang: Some("en".to_owned()),
            mouse_capture: true,
        };

        assert!(!prefs.apply_cli_overrides(&empty_cli()));
        assert_eq!(prefs.theme, ThemePreset::Charm);
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        let theme_only = CommonCliArgs {
            theme: Some(ThemePreset::Tokyo),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&theme_only));
        assert_eq!(prefs.theme, ThemePreset::Tokyo);
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        let lang_only = CommonCliArgs {
            lang: Some("fr".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&lang_only));
        assert_eq!(prefs.theme, ThemePreset::Tokyo);
        assert_eq!(prefs.lang.as_deref(), Some("fr"));

        let both = CommonCliArgs {
            theme: Some(ThemePreset::Light),
            lang: Some("en".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&both));
        assert_eq!(prefs.theme, ThemePreset::Light);
        assert_eq!(prefs.lang.as_deref(), Some("en"));
    }
}
