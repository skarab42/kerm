//! Shared `[ui]` configuration preferences (`theme`, `lang`, `update_check`, `reduced_motion`)
//! across all `kerm` apps.

use kerm_core::{
    CoreError, KermPaths, SECTION_UI, UiConfig, UpdateCheckFrequency, merge_toml_section,
    parse_toml_section,
};

use crate::{presets::ThemePreset, theme::AUTO_THEME_NAME};

/// Resolved `[ui]` preferences shared across all `kerm` applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiPreferences {
    /// Selected UI theme name (built-in preset or custom `.toml` stem).
    pub theme: String,
    /// Optional preferred UI locale (`en` or `fr`).
    pub lang: Option<String>,
    /// Automatic background update check cadence (defaults to [`UpdateCheckFrequency::Daily`]).
    pub update_check: UpdateCheckFrequency,
    /// Whether reduced-motion accessibility mode is enabled (defaults to `false`).
    pub reduced_motion: bool,
    /// Whether automatic terminal light/dark theme switching (DEC Mode 2031) is enabled
    /// (defaults to `true`).
    pub theme_auto: bool,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: ThemePreset::default().as_str().to_owned(),
            lang: None,
            update_check: UpdateCheckFrequency::Daily,
            reduced_motion: false,
            theme_auto: true,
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
        let reduced_motion = ui.reduced_motion_enabled();
        let theme_auto = ui.theme_auto_enabled();
        Self {
            theme: ui
                .theme
                .as_deref()
                .and_then(normalize_pref_name)
                .unwrap_or_else(|| ThemePreset::default().as_str().to_owned()),
            lang: ui.lang,
            update_check,
            reduced_motion,
            theme_auto,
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
            reduced_motion: self.reduced_motion.then_some(true),
            theme_auto: (!self.theme_auto).then_some(false),
        };
        merge_toml_section(table, SECTION_UI, &ui)?;
        if let Some(toml::Value::Table(section)) = table.get_mut(SECTION_UI) {
            if self.lang.is_none() {
                section.remove("lang");
            }
            if !self.reduced_motion {
                section.remove("reduced_motion");
            }
            if self.theme_auto {
                section.remove("theme_auto");
            }
        }
        Ok(())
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

    /// Applies optional `theme` and `lang` overrides in place, returning `true` if any override
    /// was provided.
    ///
    /// Passing `"auto"` (case-insensitive) for `theme` enables [`Self::theme_auto`] without
    /// overwriting [`Self::theme`]; any other non-empty theme name sets [`Self::theme`] and pins
    /// [`Self::theme_auto`] to `false`.
    pub fn apply_overrides(&mut self, theme: Option<&str>, lang: Option<&str>) -> bool {
        let theme_override = theme.and_then(normalize_pref_name);
        let mut changed = theme_override.is_some();
        if let Some(theme) = theme_override {
            if theme == AUTO_THEME_NAME {
                self.theme_auto = true;
            } else {
                self.theme = theme;
                self.theme_auto = false;
            }
        }
        if let Some(lang) = lang {
            self.lang = Some(lang.to_owned());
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

#[cfg(test)]
mod tests {
    use kerm_core::{CoreError, KermPaths, SECTION_UI, UpdateCheckFrequency};

    use super::UiPreferences;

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
            reduced_motion: true,
            theme_auto: false,
        };
        prefs.write_to_table(&mut table)?;

        assert_eq!(UiPreferences::load_from_table(&table), prefs);
        assert!(table.contains_key("chat"));
        assert_eq!(
            table
                .get(SECTION_UI)
                .and_then(|v| v.get("theme_auto"))
                .and_then(toml::Value::as_bool),
            Some(false)
        );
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
                reduced_motion: false,
                theme_auto: true,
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
        assert_eq!(
            table.get(SECTION_UI).and_then(|v| v.get("theme_auto")),
            None
        );

        let mut blank_ui = toml::Table::new();
        blank_ui.insert("theme".to_owned(), toml::Value::String("   ".to_owned()));
        table.insert(SECTION_UI.to_owned(), toml::Value::Table(blank_ui));
        let loaded_blank = UiPreferences::load_from_table(&table);
        assert_eq!(loaded_blank.theme, "kerm");
        assert!(loaded_blank.theme_auto);
        Ok(())
    }

    #[test]
    fn write_to_table_clears_lang_when_none_and_preserves_unknown_keys() -> Result<(), CoreError> {
        let mut table = toml::Table::new();
        let mut custom_ui = toml::Table::new();
        custom_ui.insert("extra".to_owned(), toml::Value::Boolean(true));
        table.insert(SECTION_UI.to_owned(), toml::Value::Table(custom_ui));

        let with_lang = UiPreferences {
            theme: "tokyo-night".to_owned(),
            lang: Some("fr".to_owned()),
            update_check: UpdateCheckFrequency::Weekly,
            reduced_motion: true,
            theme_auto: false,
        };
        with_lang.write_to_table(&mut table)?;
        assert_eq!(
            UiPreferences::load_from_table(&table).lang.as_deref(),
            Some("fr")
        );
        assert!(UiPreferences::load_from_table(&table).reduced_motion);
        assert!(!UiPreferences::load_from_table(&table).theme_auto);

        let cleared = UiPreferences {
            lang: None,
            reduced_motion: false,
            theme_auto: true,
            ..with_lang
        };
        cleared.write_to_table(&mut table)?;

        let reloaded = UiPreferences::load_from_table(&table);
        assert_eq!(reloaded.lang, None);
        assert!(!reloaded.reduced_motion);
        assert!(reloaded.theme_auto);
        assert_eq!(reloaded, cleared);
        assert_eq!(
            table.get(SECTION_UI).and_then(|v| v.get("reduced_motion")),
            None
        );
        assert_eq!(
            table.get(SECTION_UI).and_then(|v| v.get("theme_auto")),
            None
        );
        assert_eq!(
            table
                .get(SECTION_UI)
                .and_then(|v| v.get("extra"))
                .and_then(toml::Value::as_bool),
            Some(true)
        );
        Ok(())
    }

    #[test]
    fn apply_overrides_updates_only_specified_fields() {
        let mut prefs = UiPreferences {
            theme: "kerm".to_owned(),
            lang: Some("en".to_owned()),
            update_check: UpdateCheckFrequency::Daily,
            reduced_motion: false,
            theme_auto: true,
        };

        assert!(!prefs.apply_overrides(None, None));
        assert_eq!(prefs.theme, "kerm");
        assert!(prefs.theme_auto);
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        assert!(prefs.apply_overrides(Some("  Nord-Dark  "), None));
        assert_eq!(prefs.theme, "nord-dark");
        assert!(!prefs.theme_auto);
        assert_eq!(prefs.lang.as_deref(), Some("en"));

        assert!(prefs.apply_overrides(Some("  AUTO  "), None));
        assert_eq!(prefs.theme, "nord-dark");
        assert!(prefs.theme_auto);

        assert!(prefs.apply_overrides(None, Some("fr")));
        assert_eq!(prefs.theme, "nord-dark");
        assert!(prefs.theme_auto);
        assert_eq!(prefs.lang.as_deref(), Some("fr"));

        assert!(prefs.apply_overrides(Some("kerm-light"), Some("en")));
        assert_eq!(prefs.theme, "kerm-light");
        assert!(!prefs.theme_auto);
        assert_eq!(prefs.lang.as_deref(), Some("en"));
    }

    #[test]
    fn update_in_config_preserves_other_ui_fields_and_sections_and_refuses_malformed_toml()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(tmp.path().to_path_buf(), false);

        let mut initial = toml::Table::new();
        let mut chat = toml::Table::new();
        chat.insert(
            "workspace".to_owned(),
            toml::Value::String("acme".to_owned()),
        );
        initial.insert("chat".to_owned(), toml::Value::Table(chat));
        UiPreferences {
            theme: "tokyo-night".to_owned(),
            lang: Some("fr".to_owned()),
            update_check: UpdateCheckFrequency::Startup,
            reduced_motion: false,
            theme_auto: true,
        }
        .write_to_table(&mut initial)?;
        paths.save_toml_table(&initial)?;

        let updated = UiPreferences::update_in_config(&paths, |ui| {
            ui.update_check = UpdateCheckFrequency::Weekly;
        })?;
        assert_eq!(
            updated,
            UiPreferences {
                theme: "tokyo-night".to_owned(),
                lang: Some("fr".to_owned()),
                update_check: UpdateCheckFrequency::Weekly,
                reduced_motion: false,
                theme_auto: true,
            }
        );

        let raw = paths.load_toml_table()?;
        assert_eq!(UiPreferences::load_from_table(&raw), updated);
        assert!(raw.contains_key("chat"));

        let broken = "[chat]\nworkspace = \"acme\"\n[ui\ntheme = \"tokyo-night\"\n";
        std::fs::write(paths.config_path(), broken)?;
        assert!(
            UiPreferences::update_in_config(&paths, |ui| ui.theme = "kerm-light".to_owned())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(paths.config_path())?, broken);

        Ok(())
    }
}
