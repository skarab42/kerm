//! Persistent `kerm-chat` configuration (backed by `<config_dir>/kerm/config.toml`) and secrets.

mod notifications;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use kerm_app::{UiConfigStore, UiPreferences};
use kerm_core::{
    AuthBackend, AuthConfig, BearerToken, ClearTokenReport, CoreError, KermPaths, SECTION_AUTH,
    SecretStore, merge_toml_section, parse_toml_section, replace_toml_subsection,
    write_toml_section,
};
pub use notifications::{NotificationConfig, NotifyMode};
use notifications::{default_true, is_false, is_true};
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "chat";

/// Persistent user preferences for `kerm-chat` (merged across `[ui]`, `[auth]`, and `[chat]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserConfig {
    /// Shared `[ui]` preferences (theme and locale).
    pub ui: UiPreferences,
    /// Shared authentication backend configuration (stored under `[auth]`).
    pub auth: AuthConfig,
    /// Optional preferred default workspace subdomain (stored under `[chat]`).
    pub workspace: Option<String>,
    /// Whether the `MUTED` sidebar section is hidden entirely (stored under `[chat]`).
    pub hide_muted: bool,
    /// Whether fenced code blocks display muted line numbers in the message stream (stored under `[chat]`, default `true`).
    pub code_line_numbers: bool,
    /// Notification and tab-title badge settings (stored under `[chat.notifications]`).
    pub notifications: NotificationConfig,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            ui: UiPreferences::default(),
            auth: AuthConfig::default(),
            workspace: None,
            hide_muted: false,
            code_line_numbers: true,
            notifications: NotificationConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ChatSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    hide_muted: bool,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    code_line_numbers: bool,
    #[serde(default, skip_serializing_if = "NotificationConfig::is_default")]
    notifications: NotificationConfig,
}

impl Default for ChatSection {
    fn default() -> Self {
        Self {
            workspace: None,
            hide_muted: false,
            code_line_numbers: true,
            notifications: NotificationConfig::default(),
        }
    }
}

/// Manages `<config_dir>/kerm/config.toml`, `<config_dir>/kerm/.env`, and chat command history.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    paths: KermPaths,
    isolated: bool,
}

impl ConfigStore {
    /// Resolves the OS-appropriate `kerm` configuration directory.
    #[must_use]
    pub fn new() -> Self {
        Self::from_paths(KermPaths::resolve())
    }

    /// Creates a [`ConfigStore`] backed by explicit [`KermPaths`].
    #[must_use]
    pub const fn from_paths(paths: KermPaths) -> Self {
        Self::with_isolation(paths, false)
    }

    /// Creates an isolated [`ConfigStore`] backed by `paths` that never accesses the host OS
    /// keyring or CWD `./.env` (reading/writing secrets exclusively via `<config_dir>/.env` and
    /// process environment variables).
    #[must_use]
    pub const fn isolated(paths: KermPaths) -> Self {
        Self::with_isolation(paths, true)
    }

    const fn with_isolation(paths: KermPaths, isolated: bool) -> Self {
        Self { paths, isolated }
    }

    fn secret_store(&self, backend: AuthBackend) -> SecretStore {
        if self.isolated {
            SecretStore::isolated(self.paths.clone())
        } else {
            SecretStore::new(self.paths.clone(), backend)
        }
    }

    /// Returns the path to `<config_dir>/kerm/.env`.
    #[must_use]
    pub fn env_path(&self) -> PathBuf {
        self.paths.env_path()
    }

    /// Returns the path to `<config_dir>/kerm/themes`.
    #[must_use]
    pub fn themes_dir(&self) -> PathBuf {
        self.paths.themes_dir()
    }

    /// Loads persisted non-message slash commands from `<config_dir>/kerm/chat-history`.
    #[must_use]
    pub fn load_command_history(&self, is_persistable: impl Fn(&str) -> bool) -> Vec<String> {
        self.paths
            .load_command_history(SERVICE_ID)
            .into_iter()
            .filter(|entry| is_persistable(entry))
            .collect()
    }

    /// Persists non-message slash-command history to `<config_dir>/kerm/chat-history` (`0600` on Unix).
    ///
    /// # Errors
    ///
    /// Returns an error if the history file cannot be written.
    pub fn save_command_history(
        &self,
        commands: &[String],
        is_persistable: impl Fn(&str) -> bool,
    ) -> Result<(), CoreError> {
        let filtered: Vec<String> = commands
            .iter()
            .filter(|entry| is_persistable(entry))
            .cloned()
            .collect();
        self.paths.save_command_history(SERVICE_ID, &filtered)?;
        Ok(())
    }

    /// Loads `[ui]`, `[auth]`, and `[chat]` from `<config_dir>/kerm/config.toml`.
    #[must_use]
    pub fn load_config(&self) -> UserConfig {
        let table = self.paths.load_config_table_or_default();
        let ui = UiPreferences::load_from_table(&table);
        let auth: AuthConfig = parse_toml_section(&table, SECTION_AUTH);
        let chat: ChatSection = parse_toml_section(&table, SERVICE_ID);

        UserConfig {
            ui,
            auth,
            workspace: chat.workspace,
            hide_muted: chat.hide_muted,
            code_line_numbers: chat.code_line_numbers,
            notifications: chat.notifications,
        }
    }

    /// Persists `[chat]` settings to `<config_dir>/kerm/config.toml`, leaving `[ui]`, `[auth]`,
    /// and any other service sections (e.g. `[meet]`, `[drive]`) untouched.
    ///
    /// # Errors
    ///
    /// Returns an error if reading, parsing, serializing, or writing `config.toml` fails.
    pub fn save_service_config(&self, config: &UserConfig) -> Result<(), CoreError> {
        let mut table = self.paths.load_toml_table()?;
        let chat = ChatSection {
            workspace: config.workspace.clone(),
            hide_muted: config.hide_muted,
            code_line_numbers: config.code_line_numbers,
            notifications: config.notifications,
        };

        write_toml_section(&mut table, SERVICE_ID, &chat)?;

        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Atomically updates `[chat.notifications]` in `<config_dir>/kerm/config.toml` while
    /// preserving `[chat].workspace`, `[chat].hide_muted`, unknown `[chat]` keys, and all
    /// unrelated sections (`[ui]`, `[auth]`, `[other]`, `[custom]`, `[meet]`, …).
    ///
    /// # Errors
    ///
    /// Returns an error if reading, parsing, serializing, or writing `config.toml` fails.
    pub fn update_notifications(
        &self,
        mutate: impl FnOnce(&mut NotificationConfig),
    ) -> Result<NotificationConfig, CoreError> {
        self.paths.update_toml_section(
            |table| {
                let chat: ChatSection = parse_toml_section(table, SERVICE_ID);
                chat.notifications
            },
            mutate,
            |notifications, table| {
                let value = (!notifications.is_default()).then_some(notifications);
                replace_toml_subsection(table, SERVICE_ID, "notifications", value)
            },
        )
    }

    /// Resolves the API token for `chat` via `kerm-core`'s hierarchical [`SecretStore`].
    #[must_use]
    pub fn resolve_token(&self) -> Option<String> {
        let auth = self.load_config().auth;
        self.secret_store(auth.backend).resolve_token(SERVICE_ID)
    }

    /// Persists `[auth] backend` into `<config_dir>/kerm/config.toml` while preserving
    /// unrelated sections (`[ui]`, `[chat]`, `[meet]`, …).
    ///
    /// # Errors
    ///
    /// Returns an error if reading, parsing, serializing, or writing `config.toml` fails.
    pub fn save_auth_backend(&self, backend: AuthBackend) -> Result<(), CoreError> {
        let mut table = self.paths.load_toml_table()?;
        merge_toml_section(&mut table, SECTION_AUTH, &AuthConfig { backend })?;
        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Saves the API token using `backend` without leaving a stale `KERM_CHAT_API_TOKEN`
    /// shadowing it on restart.
    ///
    /// # Errors
    ///
    /// Returns an error if writing to the OS keyring or `.env` file fails.
    pub fn save_token_with_backend(
        &self,
        backend: AuthBackend,
        token: &BearerToken,
    ) -> Result<(), CoreError> {
        self.secret_store(backend)
            .save_token_for_service(SERVICE_ID, token)?;
        Ok(())
    }

    /// Removes stored tokens for `chat` from the OS keyring and `<config_dir>/kerm/.env`.
    ///
    /// # Errors
    ///
    /// Returns an error if clearing the OS keyring or `.env` file fails.
    pub fn clear_token(&self) -> Result<ClearTokenReport, CoreError> {
        let auth = self.load_config().auth;
        let report = self
            .secret_store(auth.backend)
            .clear_token_for_service(SERVICE_ID)?;
        Ok(report)
    }
}

impl Default for ConfigStore {
    fn default() -> Self {
        Self::new()
    }
}

impl UiConfigStore for ConfigStore {
    fn kerm_paths(&self) -> &KermPaths {
        &self.paths
    }
}
