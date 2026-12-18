//! Shared `[tui]` configuration section (`keymap`, `mouse`) and keymaps directory resolution.

use std::path::PathBuf;

use kerm_app::{UiConfigStore, UiPreferences};
use kerm_core::{CoreError, KermPaths, merge_toml_section, parse_toml_section};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::{
    cli::{CommonCliArgs, save_if_overridden},
    keymap::KeymapPreset,
};

/// Shared `[tui]` section key in `<config_dir>/kerm/config.toml`.
pub const SECTION_TUI: &str = "tui";

/// Shared `[tui]` section in `<config_dir>/kerm/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuiConfig {
    /// Selected keybinding preset or custom `.toml` stem (e.g. `"default"`, `"vim"`, `"vscode"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keymap: Option<String>,
    /// Whether terminal mouse capture is enabled on startup (defaults to `true` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse: Option<bool>,
}

impl TuiConfig {
    /// Returns whether terminal mouse capture is enabled (`true` when `mouse` is omitted).
    #[must_use]
    pub const fn mouse_enabled(&self) -> bool {
        match self.mouse {
            Some(enabled) => enabled,
            None => true,
        }
    }
}

/// Resolved `[tui]` preferences shared across all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiPreferences {
    /// Selected keymap name (built-in preset or custom `.toml` stem).
    pub keymap: String,
    /// Whether terminal mouse capture is enabled on startup (defaults to `true`).
    pub mouse_capture: bool,
}

impl Default for TuiPreferences {
    fn default() -> Self {
        Self::from_config(&TuiConfig::default())
    }
}

fn normalize_keymap_name(raw: &str) -> Option<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    (!normalized.is_empty()).then_some(normalized)
}

impl TuiPreferences {
    fn from_config(cfg: &TuiConfig) -> Self {
        let keymap = cfg
            .keymap
            .as_deref()
            .and_then(normalize_keymap_name)
            .unwrap_or_else(|| KeymapPreset::default().as_str().to_owned());
        Self {
            keymap,
            mouse_capture: cfg.mouse_enabled(),
        }
    }

    /// Loads `[tui]` preferences from a parsed `config.toml` table, falling back to defaults.
    #[must_use]
    pub fn load_from_table(table: &toml::Table) -> Self {
        Self::from_config(&parse_toml_section(table, SECTION_TUI))
    }

    /// Loads `[tui]` preferences from `paths`, falling back to defaults if absent or malformed.
    #[must_use]
    pub fn load_from_paths(paths: &KermPaths) -> Self {
        let table = paths.load_config_table_or_default();
        Self::load_from_table(&table)
    }

    /// Merges `[tui]` preferences into `table`, preserving unknown `[tui]` keys and unrelated sections.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::TomlSerialize`] if serialization fails.
    pub fn write_to_table(&self, table: &mut toml::Table) -> Result<(), CoreError> {
        let tui = TuiConfig {
            keymap: Some(self.keymap.clone()),
            mouse: Some(self.mouse_capture),
        };
        merge_toml_section(table, SECTION_TUI, &tui)
    }

    /// Applies CLI `--keymap` override in place, returning `true` if an override was provided.
    pub fn apply_cli_overrides(&mut self, cli: &CommonCliArgs) -> bool {
        let Some(keymap) = cli.keymap.as_deref().and_then(normalize_keymap_name) else {
            return false;
        };
        self.keymap = keymap;
        true
    }
}

/// Applies `--theme`, `--lang`, and `--keymap` CLI overrides to `ui` and `tui`, persisting any
/// changed `[ui]` or `[tui]` section to `config.toml`.
pub fn apply_common_cli_overrides(
    store: &impl TuiConfigStore,
    cli: &CommonCliArgs,
    ui: &mut UiPreferences,
    tui: &mut TuiPreferences,
) {
    let ui_changed = ui.apply_overrides(cli.theme.as_deref(), cli.lang.as_deref());
    if let Some(saved) = save_if_overridden(ui_changed, || {
        store.update_ui_preferences(|prefs| {
            prefs.apply_overrides(cli.theme.as_deref(), cli.lang.as_deref());
        })
    }) {
        *ui = saved;
    }
    let tui_changed = tui.apply_cli_overrides(cli);
    if let Some(saved) = save_if_overridden(tui_changed, || {
        store.update_tui_preferences(|prefs| {
            prefs.apply_cli_overrides(cli);
        })
    }) {
        *tui = saved;
    }
}

/// Updates `target` from a persisted preference update result, logging a warning on error.
pub fn apply_persisted_preference<T>(
    target: &mut T,
    preference: &'static str,
    result: Result<T, CoreError>,
) {
    match result {
        Ok(updated) => *target = updated,
        Err(err) => warn!(preference, error = %err, "failed to persist preference"),
    }
}

/// Returns `<config_dir>/keymaps` for the given [`KermPaths`].
#[must_use]
pub fn keymaps_dir(paths: &KermPaths) -> PathBuf {
    paths.config_dir().join("keymaps")
}

/// Shared `[tui]` preference persistence for any TUI config store backed by [`KermPaths`].
pub trait TuiConfigStore: UiConfigStore {
    /// Returns `<config_dir>/keymaps`.
    fn keymaps_dir(&self) -> PathBuf {
        keymaps_dir(self.kerm_paths())
    }

    /// Loads `[tui]` preferences from `<config_dir>/kerm/config.toml`.
    fn load_tui_preferences(&self) -> TuiPreferences {
        TuiPreferences::load_from_paths(self.kerm_paths())
    }

    /// Loads the current `[tui]` section from disk, applies `mutate`, and persists only `[tui]`,
    /// leaving all unrelated `[tui]` fields and other sections untouched.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if reading, parsing, serializing, or writing `config.toml` fails.
    fn update_tui_preferences(
        &self,
        mutate: impl FnOnce(&mut TuiPreferences),
    ) -> Result<TuiPreferences, CoreError> {
        self.kerm_paths().update_toml_section(
            TuiPreferences::load_from_table,
            mutate,
            TuiPreferences::write_to_table,
        )
    }
}

impl<T: UiConfigStore + ?Sized> TuiConfigStore for T {}

#[cfg(test)]
mod tests {
    use kerm_app::{UiConfigStore, UiPreferences};
    use kerm_core::{CoreError, KermPaths, UpdateCheckFrequency};

    use super::{SECTION_TUI, TuiConfig, TuiPreferences, apply_common_cli_overrides, keymaps_dir};
    use crate::cli::CommonCliArgs;

    struct TestConfigStore(KermPaths);

    impl UiConfigStore for TestConfigStore {
        fn kerm_paths(&self) -> &KermPaths {
            &self.0
        }
    }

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
    fn tui_config_roundtrips_and_defaults_mouse_to_enabled() -> Result<(), toml::de::Error> {
        assert!(TuiConfig::default().mouse_enabled());
        let cfg = TuiConfig {
            keymap: Some("vim".to_owned()),
            mouse: Some(false),
        };
        assert!(!cfg.mouse_enabled());
        let encoded = toml::to_string_pretty(&cfg).unwrap_or_default();
        let decoded: TuiConfig = toml::from_str(&encoded)?;
        assert_eq!(decoded, cfg);
        assert!(!decoded.mouse_enabled());
        Ok(())
    }

    #[test]
    fn tui_preferences_roundtrip_normalizes_and_preserves_unknown_keys() -> Result<(), CoreError> {
        let mut table = toml::Table::new();
        assert_eq!(
            TuiPreferences::load_from_table(&table),
            TuiPreferences::default()
        );

        let mut custom = toml::Table::new();
        custom.insert(
            "keymap".to_owned(),
            toml::Value::String("  My-Vim  ".to_owned()),
        );
        custom.insert("mouse".to_owned(), toml::Value::Boolean(false));
        custom.insert("extra".to_owned(), toml::Value::Integer(7));
        table.insert(SECTION_TUI.to_owned(), toml::Value::Table(custom));

        let loaded = TuiPreferences::load_from_table(&table);
        assert_eq!(
            loaded,
            TuiPreferences {
                keymap: "my-vim".to_owned(),
                mouse_capture: false,
            }
        );

        loaded.write_to_table(&mut table)?;
        assert_eq!(
            table
                .get(SECTION_TUI)
                .and_then(|v| v.get("extra"))
                .and_then(toml::Value::as_integer),
            Some(7)
        );

        let mut blank = toml::Table::new();
        blank.insert("keymap".to_owned(), toml::Value::String("   ".to_owned()));
        table.insert(SECTION_TUI.to_owned(), toml::Value::Table(blank));
        assert_eq!(TuiPreferences::load_from_table(&table).keymap, "default");
        Ok(())
    }

    #[test]
    fn tui_preferences_cli_override_and_update_in_config() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut prefs = TuiPreferences::default();
        assert!(!prefs.apply_cli_overrides(&empty_cli()));
        let cli = CommonCliArgs {
            keymap: Some("  VSCode  ".to_owned()),
            ..empty_cli()
        };
        assert!(prefs.apply_cli_overrides(&cli));
        assert_eq!(prefs.keymap, "vscode");

        let dir = std::env::temp_dir().join(format!("kerm-tui-cfg-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        assert_eq!(keymaps_dir(&paths), dir.join("keymaps"));

        let updated = paths.update_toml_section(
            TuiPreferences::load_from_table,
            |tui| {
                tui.keymap = "vim".to_owned();
                tui.mouse_capture = false;
            },
            TuiPreferences::write_to_table,
        )?;
        assert_eq!(TuiPreferences::load_from_paths(&paths), updated);

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn apply_common_cli_overrides_persists_ui_and_tui_and_preserves_unrelated_sections()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-tui-cli-overrides-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        let initial = "[chat]\nworkspace = \"acme\"\n\n[ui]\ntheme = \"charm\"\nupdate_check = \"weekly\"\n\n[tui]\nkeymap = \"default\"\nmouse = false\n";
        std::fs::create_dir_all(paths.config_dir())?;
        std::fs::write(paths.config_path(), initial)?;

        let store = TestConfigStore(paths.clone());
        let initial_table = paths.load_toml_table()?;
        let mut ui = UiPreferences::load_from_table(&initial_table);
        let mut tui = TuiPreferences::load_from_table(&initial_table);
        let cli = CommonCliArgs {
            theme: Some("  Tokyo  ".to_owned()),
            lang: Some("fr".to_owned()),
            keymap: Some("  Vim  ".to_owned()),
            ..empty_cli()
        };

        apply_common_cli_overrides(&store, &cli, &mut ui, &mut tui);

        assert_eq!(ui.theme, "tokyo");
        assert_eq!(ui.lang.as_deref(), Some("fr"));
        assert_eq!(ui.update_check, UpdateCheckFrequency::Weekly);
        assert_eq!(tui.keymap, "vim");
        assert!(!tui.mouse_capture);

        let reloaded = paths.load_toml_table()?;
        assert_eq!(UiPreferences::load_from_table(&reloaded), ui);
        assert_eq!(TuiPreferences::load_from_table(&reloaded), tui);
        assert_eq!(
            reloaded
                .get("chat")
                .and_then(|v| v.get("workspace"))
                .and_then(toml::Value::as_str),
            Some("acme")
        );

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
