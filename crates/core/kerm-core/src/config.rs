//! Shared suite configuration (`<config_dir>/kerm/config.toml`) and OS directory resolution.

mod sections;
#[cfg(test)]
mod tests;
mod toml_section;
mod update_check;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::{BaseDirs, ProjectDirs};
pub use sections::{AuthBackend, AuthConfig, UiConfig};
pub use toml_section::{
    merge_toml_section, parse_toml_section, replace_toml_subsection, write_toml_section,
};
use tracing::warn;
pub use update_check::{ENV_NO_UPDATE_CHECK, UpdateCheckFrequency, env_disable_update_check};

use crate::{
    CoreError,
    fs_security::{restrict_dir_permissions, write_file_atomic, write_secret_file},
};

/// Suite directory identifier used under OS config/data roots (`<config_dir>/kerm`).
pub const SUITE_DIR_NAME: &str = "kerm";

/// Optional environment variable overriding the suite configuration directory.
pub const ENV_CONFIG_DIR: &str = "KERM_CONFIG_DIR";

/// Optional environment variable overriding the suite local data directory.
pub const ENV_DATA_DIR: &str = "KERM_DATA_DIR";

/// Optional environment variable overriding the suite cache directory.
pub const ENV_CACHE_DIR: &str = "KERM_CACHE_DIR";

/// Shared `[ui]` section key in `<config_dir>/kerm/config.toml`.
pub const SECTION_UI: &str = "ui";

/// Shared `[auth]` section key in `<config_dir>/kerm/config.toml`.
pub const SECTION_AUTH: &str = "auth";

/// Resolved OS-appropriate directories for the `kerm` suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KermPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    allow_secret_persistence: bool,
    use_os_keyring: bool,
}

impl KermPaths {
    /// Resolves OS-appropriate config, data, and cache directories for `kerm`, honoring optional
    /// non-empty [`ENV_CONFIG_DIR`], [`ENV_DATA_DIR`], and [`ENV_CACHE_DIR`] overrides before
    /// falling back to OS directories, `~/.kerm`, or a non-secret temporary directory.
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
        if let Some(dir) = non_empty_env(&get_env, ENV_CACHE_DIR) {
            resolved.cache_dir = PathBuf::from(dir);
        }
        resolved
    }

    fn resolve_os_defaults() -> Self {
        if let Some(dirs) = ProjectDirs::from("", "", SUITE_DIR_NAME) {
            return Self {
                config_dir: dirs.config_dir().to_path_buf(),
                data_dir: dirs.data_local_dir().to_path_buf(),
                cache_dir: dirs.cache_dir().to_path_buf(),
                allow_secret_persistence: true,
                use_os_keyring: true,
            };
        }
        if let Some(base) = BaseDirs::new() {
            let root = base.home_dir().join(format!(".{SUITE_DIR_NAME}"));
            return Self {
                config_dir: root.clone(),
                data_dir: root.clone(),
                cache_dir: root,
                allow_secret_persistence: true,
                use_os_keyring: true,
            };
        }
        let tmp = std::env::temp_dir().join(format!("{SUITE_DIR_NAME}-config"));
        Self {
            config_dir: tmp.clone(),
            data_dir: tmp.clone(),
            cache_dir: tmp,
            allow_secret_persistence: false,
            use_os_keyring: true,
        }
    }

    /// Creates a [`KermPaths`] rooted at a custom directory (primarily for tests).
    ///
    /// Disables host OS keyring access (`use_os_keyring() == false`) so isolated
    /// directory paths never read, overwrite, or delete real OS credentials.
    #[must_use]
    pub fn from_dir(dir: PathBuf, allow_secret_persistence: bool) -> Self {
        Self {
            config_dir: dir.clone(),
            data_dir: dir.clone(),
            cache_dir: dir,
            allow_secret_persistence,
            use_os_keyring: false,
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

    /// Returns the suite cache directory (used for disposable caches).
    #[must_use]
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Returns whether persisting secrets into [`Self::config_dir`] is permitted.
    #[must_use]
    pub const fn allow_secret_persistence(&self) -> bool {
        self.allow_secret_persistence
    }

    /// Returns whether host OS keyring access is enabled (`false` for [`Self::from_dir`]).
    #[must_use]
    pub const fn use_os_keyring(&self) -> bool {
        self.use_os_keyring
    }

    /// Returns `<config_dir>/config.toml`.
    #[must_use]
    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.toml")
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
                    filename = %crate::log_filename(&self.config_path()),
                    error = %err,
                    "failed to load config.toml; using defaults"
                );
                toml::Table::new()
            }
        }
    }

    /// Atomically persists a TOML table to `<config_dir>/config.toml`, preserving unrelated
    /// service sections.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] or [`CoreError::TomlSerialize`] if writing fails.
    pub fn save_toml_table(&self, table: &toml::Table) -> Result<(), CoreError> {
        let serialized = toml::to_string_pretty(table)?;
        write_file_atomic(&self.config_path(), serialized.as_bytes())?;
        Ok(())
    }

    /// Loads `<config_dir>/config.toml`, loads a section via `load`, applies `mutate`, writes it
    /// back via `write`, and atomically saves the table (refusing to overwrite malformed TOML).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if loading, serializing, or saving fails.
    pub fn update_toml_section<T>(
        &self,
        load: impl FnOnce(&toml::Table) -> T,
        mutate: impl FnOnce(&mut T),
        write: impl FnOnce(&T, &mut toml::Table) -> Result<(), CoreError>,
    ) -> Result<T, CoreError> {
        let mut table = self.load_toml_table()?;
        let mut value = load(&table);
        mutate(&mut value);
        write(&value, &mut table)?;
        self.save_toml_table(&table)?;
        Ok(value)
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
                    filename = %crate::log_filename(&path),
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
