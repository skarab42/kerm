//! Shared suite configuration (`<config_dir>/kerm/config.toml`) and OS directory resolution.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::{BaseDirs, ProjectDirs};
use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Suite directory identifier used under OS config/data roots (`<config_dir>/kerm`).
pub const SUITE_DIR_NAME: &str = "kerm";

/// Secret storage backend preference under `[auth]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthBackend {
    /// Persist tokens in `<config_dir>/kerm/.env` (`0600` on Unix).
    #[default]
    Env,
    /// Prefer the OS keyring when available, falling back to `.env`.
    Auto,
    /// Require the OS keyring (fails explicitly if unavailable).
    Keyring,
}

/// Shared `[auth]` section in `<config_dir>/kerm/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Preferred secret storage backend (`env`, `auto`, or `keyring`).
    #[serde(default)]
    pub backend: AuthBackend,
}

/// Shared `[ui]` section in `<config_dir>/kerm/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiConfig {
    /// Selected UI theme preset name (e.g. `"charm"`, `"tokyo"`, `"laurent"`, `"light"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Optional preferred UI locale (`"en"` or `"fr"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

/// Resolved OS-appropriate directories for the `kerm` suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KermPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    allow_secret_persistence: bool,
}

impl KermPaths {
    /// Resolves OS-appropriate config and data directories for `kerm`, falling back to
    /// `~/.kerm` or a non-secret temporary directory.
    #[must_use]
    pub fn resolve() -> Self {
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
}

/// Formats a filesystem path compactly for TUI display: replaces the user's home directory
/// with `~` and middle-truncates with `…` if it still exceeds `max_chars`.
#[must_use]
pub fn shorten_path_display(raw: &str, max_chars: usize) -> String {
    let home_replaced = BaseDirs::new()
        .and_then(|base| base.home_dir().to_str().map(str::to_owned))
        .and_then(|home| raw.strip_prefix(&home).map(|rest| format!("~{rest}")))
        .unwrap_or_else(|| raw.to_owned());

    truncate_middle(&home_replaced, max_chars)
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return text.to_owned();
    }

    let tail_len = (max_chars - 1) * 2 / 3;
    let head_len = (max_chars - 1).saturating_sub(tail_len);
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::{AuthBackend, AuthConfig, UiConfig, truncate_middle};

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
        };
        let encoded = toml::to_string_pretty(&ui).unwrap_or_default();
        let decoded: UiConfig = toml::from_str(&encoded)?;
        assert_eq!(decoded, ui);
        Ok(())
    }

    #[test]
    fn middle_truncates_long_paths_keeping_start_and_end() {
        let long = r"~\AppData\Roaming\kerm\config\very-long-subdir\.env";
        let short = truncate_middle(long, 30);
        assert_eq!(short.chars().count(), 30);
        assert!(short.starts_with(r"~\App"));
        assert!(short.ends_with(r"\.env"));
        assert!(short.contains('…'));
    }

    #[test]
    fn load_toml_table_returns_empty_when_missing_and_errors_on_malformed_toml()
    -> Result<(), crate::CoreError> {
        let dir = std::env::temp_dir().join(format!("kerm-cfg-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = super::KermPaths::from_dir(dir.clone(), true);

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
}
