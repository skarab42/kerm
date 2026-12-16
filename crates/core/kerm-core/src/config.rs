//! Shared suite configuration (`<config_dir>/kerm/config.toml`) and OS directory resolution.

mod sections;
mod update_check;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::{BaseDirs, ProjectDirs};
pub use sections::{AuthBackend, AuthConfig, UiConfig};
use serde::{Serialize, de::DeserializeOwned};
use tracing::warn;
pub use update_check::{ENV_NO_UPDATE_CHECK, UpdateCheckFrequency, env_disable_update_check};

use crate::{
    CoreError,
    fs_security::{restrict_dir_permissions, write_secret_file},
};

/// Suite directory identifier used under OS config/data roots (`<config_dir>/kerm`).
pub const SUITE_DIR_NAME: &str = "kerm";

/// Optional environment variable overriding the suite configuration directory.
pub const ENV_CONFIG_DIR: &str = "KERM_CONFIG_DIR";

/// Optional environment variable overriding the suite local data directory.
pub const ENV_DATA_DIR: &str = "KERM_DATA_DIR";

/// Shared `[ui]` section key in `<config_dir>/kerm/config.toml`.
pub const SECTION_UI: &str = "ui";

/// Shared `[auth]` section key in `<config_dir>/kerm/config.toml`.
pub const SECTION_AUTH: &str = "auth";

/// Resolved OS-appropriate directories for the `kerm` suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KermPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    allow_secret_persistence: bool,
}

impl KermPaths {
    /// Resolves OS-appropriate config and data directories for `kerm`, honoring optional
    /// non-empty [`ENV_CONFIG_DIR`] and [`ENV_DATA_DIR`] overrides before falling back to
    /// OS directories, `~/.kerm`, or a non-secret temporary directory.
    #[must_use]
    pub fn resolve() -> Self {
        Self::resolve_with_env(|key| std::env::var(key).ok())
    }

    fn resolve_with_env(get_env: impl Fn(&str) -> Option<String>) -> Self {
        let mut resolved = Self::resolve_os_defaults();
        if let Some(dir) = non_empty_env(&get_env, ENV_CONFIG_DIR) {
            resolved.config_dir = PathBuf::from(dir);
            resolved.allow_secret_persistence = true;
        }
        if let Some(dir) = non_empty_env(&get_env, ENV_DATA_DIR) {
            resolved.data_dir = PathBuf::from(dir);
        }
        resolved
    }

    fn resolve_os_defaults() -> Self {
        if let Some(dirs) = ProjectDirs::from("", "", SUITE_DIR_NAME) {
            return Self {
                config_dir: dirs.config_dir().to_path_buf(),
                data_dir: dirs.data_local_dir().to_path_buf(),
                allow_secret_persistence: true,
            };
        }
        if let Some(base) = BaseDirs::new() {
            let root = base.home_dir().join(format!(".{SUITE_DIR_NAME}"));
            return Self {
                config_dir: root.clone(),
                data_dir: root,
                allow_secret_persistence: true,
            };
        }
        let tmp = std::env::temp_dir().join(format!("{SUITE_DIR_NAME}-config"));
        Self {
            config_dir: tmp.clone(),
            data_dir: tmp,
            allow_secret_persistence: false,
        }
    }

    /// Creates a [`KermPaths`] rooted at a custom directory (primarily for tests).
    #[must_use]
    pub fn from_dir(dir: PathBuf, allow_secret_persistence: bool) -> Self {
        Self {
            config_dir: dir.clone(),
            data_dir: dir,
            allow_secret_persistence,
        }
    }

    /// Returns the suite configuration directory.
    #[must_use]
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// Returns the suite local data directory (used for log files).
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Returns whether persisting secrets into [`Self::config_dir`] is permitted.
    #[must_use]
    pub const fn allow_secret_persistence(&self) -> bool {
        self.allow_secret_persistence
    }

    /// Returns `<config_dir>/config.toml`.
    #[must_use]
    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// Returns `<config_dir>/keymap.toml`.
    #[must_use]
    pub fn keymap_path(&self) -> PathBuf {
        self.config_dir.join("keymap.toml")
    }

    /// Returns `<config_dir>/themes`.
    #[must_use]
    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    /// Returns `<config_dir>/.env`.
    #[must_use]
    pub fn env_path(&self) -> PathBuf {
        self.config_dir.join(".env")
    }

    /// Returns `<config_dir>/<service>-history` (or `history` when `service` is empty).
    #[must_use]
    pub fn history_path(&self, service: &str) -> PathBuf {
        if service.is_empty() {
            self.config_dir.join("history")
        } else {
            self.config_dir.join(format!("{service}-history"))
        }
    }

    /// Returns `<data_dir>/<app_name>.log`.
    #[must_use]
    pub fn log_path(&self, app_name: &str) -> PathBuf {
        self.data_dir.join(format!("{app_name}.log"))
    }

    /// Returns `<data_dir>/update-state.json`.
    #[must_use]
    pub fn update_state_path(&self) -> PathBuf {
        self.data_dir.join("update-state.json")
    }

    /// Loads `<config_dir>/config.toml` as a generic TOML table, returning an empty table if absent.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] on non-`NotFound` read failures or [`CoreError::TomlDeserialize`]
    /// if the file contains invalid TOML.
    pub fn load_toml_table(&self) -> Result<toml::Table, CoreError> {
        let raw = match fs::read_to_string(self.config_path()) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(toml::Table::new()),
            Err(err) => return Err(CoreError::Io(err)),
        };
        Ok(toml::from_str(&raw)?)
    }

    /// Loads `<config_dir>/config.toml` as a generic TOML table, logging a warning and returning
    /// an empty table if the file cannot be read or contains malformed TOML.
    #[must_use]
    pub fn load_config_table_or_default(&self) -> toml::Table {
        match self.load_toml_table() {
            Ok(table) => table,
            Err(err) => {
                warn!(
                    path = %self.config_path().display(),
                    error = %err,
                    "failed to load config.toml; using defaults"
                );
                toml::Table::new()
            }
        }
    }

    /// Persists a TOML table to `<config_dir>/config.toml`, preserving unrelated service sections.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] or [`CoreError::TomlSerialize`] if writing fails.
    pub fn save_toml_table(&self, table: &toml::Table) -> Result<(), CoreError> {
        fs::create_dir_all(&self.config_dir)?;
        let serialized = toml::to_string_pretty(table)?;
        fs::write(self.config_path(), serialized)?;
        Ok(())
    }

    /// Loads persisted slash commands from `<config_dir>/<service>-history`.
    ///
    /// Returns an empty vector if the file does not exist or cannot be read, filtering out
    /// blank lines, non-command lines, and `//` escaped lines.
    #[must_use]
    pub fn load_command_history(&self, service: &str) -> Vec<String> {
        let path = self.history_path(service);
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(err) => {
                warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to read command history; starting empty"
                );
                return Vec::new();
            }
        };
        raw.lines()
            .map(str::trim)
            .filter(|line| is_persistable_slash_command(line))
            .map(str::to_owned)
            .collect()
    }

    /// Persists slash-command history to `<config_dir>/<service>-history` (`0600` on Unix).
    ///
    /// No-ops when [`Self::allow_secret_persistence`] is `false`. Non-command and `//` lines
    /// are filtered out before writing.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] if creating the directory, setting permissions, or writing fails.
    pub fn save_command_history(
        &self,
        service: &str,
        commands: &[String],
    ) -> Result<(), CoreError> {
        if !self.allow_secret_persistence {
            return Ok(());
        }
        fs::create_dir_all(&self.config_dir)?;
        restrict_dir_permissions(&self.config_dir)?;
        let filtered: Vec<&str> = commands
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|line| is_persistable_slash_command(line))
            .collect();
        let content = if filtered.is_empty() {
            String::new()
        } else {
            format!("{}\n", filtered.join("\n"))
        };
        write_secret_file(&self.history_path(service), &content)?;
        Ok(())
    }
}

/// Returns `true` when `line` is a single-line slash command safe to persist in history
/// (starts with `/`, is not a `//`-escaped message, and contains no `\n` or `\r`).
#[must_use]
pub fn is_persistable_slash_command(line: &str) -> bool {
    line.starts_with('/') && !line.starts_with("//") && !line.contains(['\n', '\r'])
}

/// Deserializes `[section]` from a TOML table, logging a warning and falling back to
/// [`Default::default`] if the section is absent or malformed.
#[must_use]
pub fn parse_toml_section<T: DeserializeOwned + Default>(table: &toml::Table, section: &str) -> T {
    let Some(value) = table.get(section).cloned() else {
        return T::default();
    };
    match value.try_into() {
        Ok(parsed) => parsed,
        Err(err) => {
            warn!(
                section,
                error = %err,
                "invalid config.toml section; using defaults"
            );
            T::default()
        }
    }
}

/// Serializes `value` and writes it into `[section]` of `table`, leaving unrelated sections intact.
///
/// # Errors
///
/// Returns [`CoreError::TomlSerialize`] if `value` cannot be converted into a TOML value.
pub fn write_toml_section<T: Serialize>(
    table: &mut toml::Table,
    section: &str,
    value: &T,
) -> Result<(), CoreError> {
    table.insert(section.to_owned(), toml::Value::try_from(value)?);
    Ok(())
}

fn non_empty_env(get_env: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    get_env(key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Returns the current user's home directory, if the OS reports one.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    BaseDirs::new().map(|base| base.home_dir().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{
        AuthBackend, AuthConfig, KermPaths, UiConfig, UpdateCheckFrequency, parse_toml_section,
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
            keymap: Some("vim".to_owned()),
            lang: Some("fr".to_owned()),
            mouse: Some(false),
            update_check: Some(UpdateCheckFrequency::Weekly),
        };
        assert!(!ui.mouse_enabled());
        assert!(UiConfig::default().mouse_enabled());
        assert_eq!(ui.update_check_frequency(), UpdateCheckFrequency::Weekly);
        assert_eq!(
            UiConfig::default().update_check_frequency(),
            UpdateCheckFrequency::Daily
        );
        let encoded = toml::to_string_pretty(&ui).unwrap_or_default();
        let decoded: UiConfig = toml::from_str(&encoded)?;
        assert_eq!(decoded, ui);
        assert!(!decoded.mouse_enabled());

        let paths = KermPaths::from_dir(std::path::PathBuf::from("/tmp/kerm-test"), false);
        assert_eq!(
            paths.keymap_path(),
            std::path::PathBuf::from("/tmp/kerm-test/keymap.toml")
        );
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
    fn load_toml_table_returns_empty_when_missing_and_errors_on_malformed_toml()
    -> Result<(), crate::CoreError> {
        let dir = std::env::temp_dir().join(format!("kerm-cfg-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), true);

        assert!(paths.load_toml_table()?.is_empty());

        std::fs::create_dir_all(&dir)?;
        std::fs::write(paths.config_path(), "[ui\ntheme = \"charm\"\n")?;
        assert!(matches!(
            paths.load_toml_table(),
            Err(crate::CoreError::TomlDeserialize(_))
        ));

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn parse_toml_section_handles_valid_missing_and_malformed_sections() {
        let mut table = toml::Table::new();
        let mut ui = toml::Table::new();
        ui.insert("theme".to_owned(), toml::Value::String("tokyo".to_owned()));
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
                theme: Some("tokyo".to_owned()),
                keymap: None,
                lang: Some("fr".to_owned()),
                mouse: None,
                update_check: None,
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
        let dir =
            std::env::temp_dir().join(format!("kerm-cfg-default-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);

        assert!(paths.load_config_table_or_default().is_empty());

        std::fs::create_dir_all(&dir)?;
        std::fs::write(paths.config_path(), "[ui\ntheme = \"charm\"\n")?;
        assert!(paths.load_config_table_or_default().is_empty());

        std::fs::write(paths.config_path(), "[ui]\ntheme = \"laurent\"\n")?;
        let loaded = paths.load_config_table_or_default();
        let ui: UiConfig = parse_toml_section(&loaded, "ui");
        assert_eq!(ui.theme.as_deref(), Some("laurent"));

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn write_toml_section_roundtrips_and_preserves_unrelated_sections()
    -> Result<(), crate::CoreError> {
        let dir =
            std::env::temp_dir().join(format!("kerm-cfg-section-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);

        let mut initial = toml::Table::new();
        let unrelated = toml::Table::from_iter([("flag".to_owned(), toml::Value::Boolean(true))]);
        initial.insert("other".to_owned(), toml::Value::Table(unrelated));
        let initial_ui = UiConfig {
            theme: Some("charm".to_owned()),
            keymap: None,
            lang: Some("en".to_owned()),
            mouse: None,
            update_check: None,
        };
        write_toml_section(&mut initial, "ui", &initial_ui)?;
        paths.save_toml_table(&initial)?;

        let mut table = paths.load_toml_table()?;
        let updated_ui = UiConfig {
            theme: Some("tokyo".to_owned()),
            keymap: Some("vscode".to_owned()),
            lang: None,
            mouse: Some(false),
            update_check: Some(UpdateCheckFrequency::Off),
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

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn command_history_roundtrips_and_filters_non_commands() -> Result<(), crate::CoreError> {
        let dir =
            std::env::temp_dir().join(format!("kerm-cfg-history-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), true);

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

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn save_command_history_noops_when_secret_persistence_disabled() -> Result<(), crate::CoreError>
    {
        let dir =
            std::env::temp_dir().join(format!("kerm-cfg-history-noop-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);

        paths.save_command_history("chat", &["/help".to_owned()])?;
        assert!(!paths.history_path("chat").exists());
        assert!(!dir.exists());
        Ok(())
    }

    #[test]
    fn save_command_history_filters_multiline_and_cr_entries() -> Result<(), crate::CoreError> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-cfg-history-multiline-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), true);

        let commands = vec![
            "/help".to_owned(),
            "/cmd\nline2".to_owned(),
            "/cmd\rline2".to_owned(),
            "/quit".to_owned(),
        ];
        paths.save_command_history("chat", &commands)?;
        assert_eq!(paths.load_command_history("chat"), vec!["/help", "/quit"]);

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn resolve_honors_non_empty_config_and_data_dir_env_overrides() {
        let base = std::env::temp_dir();
        let cfg = base.join("kerm-env-cfg");
        let data = base.join("kerm-env-data");
        let cfg_str = cfg.to_string_lossy().into_owned();
        let data_str = data.to_string_lossy().into_owned();

        let both = KermPaths::resolve_with_env(|key| match key {
            super::ENV_CONFIG_DIR => Some(format!("  {cfg_str}  ")),
            super::ENV_DATA_DIR => Some(data_str.clone()),
            _ => None,
        });
        assert_eq!(both.config_dir(), cfg.as_path());
        assert_eq!(both.data_dir(), data.as_path());
        assert!(both.allow_secret_persistence());

        let defaults = KermPaths::resolve_with_env(|_| None);
        let blank = KermPaths::resolve_with_env(|key| match key {
            super::ENV_CONFIG_DIR => Some("   ".to_owned()),
            super::ENV_DATA_DIR => Some(String::new()),
            _ => None,
        });
        assert_eq!(blank, defaults);

        let config_only = KermPaths::resolve_with_env(|key| match key {
            super::ENV_CONFIG_DIR => Some(cfg_str.clone()),
            _ => None,
        });
        assert_eq!(config_only.config_dir(), cfg.as_path());
        assert_eq!(config_only.data_dir(), defaults.data_dir());
    }
}
