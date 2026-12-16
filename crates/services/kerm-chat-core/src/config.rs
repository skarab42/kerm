//! Persistent `kerm-chat` configuration (backed by `<config_dir>/kerm/config.toml`) and secrets.

use std::path::PathBuf;

use kerm_app::{UiConfigStore, UiPreferences};
use kerm_core::{
    AuthBackend, AuthConfig, BearerToken, ClearTokenReport, CoreError, KermPaths, SECTION_AUTH,
    SecretStore, parse_toml_section, write_toml_section,
};
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "chat";

/// Notification trigger level persisted under `[chat.notifications]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum NotifyMode {
    /// Never emit desktop/terminal notifications or bell alerts.
    #[default]
    Off = 0,
    /// Notify on DMs, group messages, and direct/channel mentions (`@user`, `@all`, `@here`, `@channel`).
    Mentions = 1,
    /// Notify on every incoming message in non-muted channels.
    All = 2,
}

impl NotifyMode {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    const fn is_default(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// Returns the 0-based radio index (`0..=2`) for the `/notify` modal.
    #[must_use]
    pub const fn as_index(self) -> usize {
        self as usize
    }

    /// Parses a CLI/slash-command argument (`off`, `mentions`, `all`) case-insensitively.
    #[must_use]
    pub fn parse_arg(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("off") {
            Some(Self::Off)
        } else if trimmed.eq_ignore_ascii_case("mentions") {
            Some(Self::Mentions)
        } else if trimmed.eq_ignore_ascii_case("all") {
            Some(Self::All)
        } else {
            None
        }
    }
}

/// Persistent notification preferences stored under `[chat.notifications]` in `config.toml`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "TOML notification preference flags persisted in config.toml"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationConfig {
    /// Trigger level (`off` by default).
    #[serde(default, skip_serializing_if = "NotifyMode::is_default")]
    pub mode: NotifyMode,
    /// Emit desktop or terminal OSC notifications when `mode != Off` (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub desktop: bool,
    /// Ring the terminal bell (`\x07`) when `mode != Off` (default `false`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub bell: bool,
    /// Show `(N) kerm-chat` unread badge in the terminal tab/window title (`OSC 0`, default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub title_badge: bool,
    /// Include author and truncated message snippet in desktop/terminal alerts (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub preview: bool,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            mode: NotifyMode::Off,
            desktop: true,
            bell: false,
            title_badge: true,
            preview: true,
        }
    }
}

impl NotificationConfig {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

const fn default_true() -> bool {
    true
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T signature"
)]
const fn is_true(value: &bool) -> bool {
    *value
}

/// Persistent user preferences for `kerm-chat` (merged across `[ui]`, `[auth]`, and `[chat]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserConfig {
    /// Shared `[ui]` preferences (theme and locale).
    pub ui: UiPreferences,
    /// Shared authentication backend configuration (stored under `[auth]`).
    pub auth: AuthConfig,
    /// Optional preferred default workspace subdomain (stored under `[chat]`).
    pub workspace: Option<String>,
    /// Sidebar section IDs currently collapsed by the user (stored under `[chat]`).
    pub collapsed_sections: Vec<String>,
    /// Whether the `MUTED` sidebar section is hidden entirely (stored under `[chat]`).
    pub hide_muted: bool,
    /// Notification and tab-title badge settings (stored under `[chat.notifications]`).
    pub notifications: NotificationConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChatSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    collapsed_sections: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    hide_muted: bool,
    #[serde(default, skip_serializing_if = "NotificationConfig::is_default")]
    notifications: NotificationConfig,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T signature"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// Manages `<config_dir>/kerm/config.toml`, `<config_dir>/kerm/.env`, and chat command history.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    paths: KermPaths,
}

impl ConfigStore {
    /// Resolves the OS-appropriate `kerm` configuration directory.
    #[must_use]
    pub fn new() -> Self {
        Self {
            paths: KermPaths::resolve(),
        }
    }

    /// Creates a [`ConfigStore`] backed by explicit [`KermPaths`].
    #[must_use]
    pub const fn from_paths(paths: KermPaths) -> Self {
        Self { paths }
    }

    /// Returns the path to `<config_dir>/kerm/.env`.
    #[must_use]
    pub fn env_path(&self) -> PathBuf {
        self.paths.env_path()
    }

    /// Returns the path to `<config_dir>/kerm/keymap.toml`.
    #[must_use]
    pub fn keymap_path(&self) -> PathBuf {
        self.paths.keymap_path()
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
            collapsed_sections: chat.collapsed_sections,
            hide_muted: chat.hide_muted,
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
            collapsed_sections: config.collapsed_sections.clone(),
            hide_muted: config.hide_muted,
            notifications: config.notifications,
        };

        write_toml_section(&mut table, SERVICE_ID, &chat)?;

        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Resolves the API token for `chat` via `kerm-core`'s hierarchical [`SecretStore`].
    #[must_use]
    pub fn resolve_token(&self) -> Option<String> {
        let auth = self.load_config().auth;
        SecretStore::new(self.paths.clone(), auth.backend).resolve_token(SERVICE_ID)
    }

    /// Persists `[auth] backend` into `<config_dir>/kerm/config.toml` while preserving
    /// unrelated sections (`[ui]`, `[chat]`, `[meet]`, …).
    ///
    /// # Errors
    ///
    /// Returns an error if reading, parsing, serializing, or writing `config.toml` fails.
    pub fn save_auth_backend(&self, backend: AuthBackend) -> Result<(), CoreError> {
        let mut table = self.paths.load_toml_table()?;
        write_toml_section(&mut table, SECTION_AUTH, &AuthConfig { backend })?;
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
        SecretStore::new(self.paths.clone(), backend).save_token_for_service(SERVICE_ID, token)?;
        Ok(())
    }

    /// Removes stored tokens for `chat` from the OS keyring and `<config_dir>/kerm/.env`.
    ///
    /// # Errors
    ///
    /// Returns an error if clearing the OS keyring or `.env` file fails.
    pub fn clear_token(&self) -> Result<ClearTokenReport, CoreError> {
        let auth = self.load_config().auth;
        let report = SecretStore::new(self.paths.clone(), auth.backend)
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

#[cfg(test)]
mod tests {
    use kerm_app::{UiConfigStore, UiPreferences};
    use kerm_core::{AuthBackend, AuthConfig, KermPaths, SECTION_AUTH, write_toml_section};

    use super::{ConfigStore, NotificationConfig, NotifyMode, UserConfig};

    #[test]
    fn hierarchical_config_roundtrips_and_preserves_other_services()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("kerm-chat-cfg-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);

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

        let store = ConfigStore {
            paths: paths.clone(),
        };
        let expected_ui = UiPreferences {
            theme: "laurent".to_owned(),
            lang: Some("fr".to_owned()),
            mouse_capture: false,
            ..UiPreferences::default()
        };
        store.update_ui_preferences(|ui| *ui = expected_ui.clone())?;

        let cfg = UserConfig {
            ui: expected_ui,
            auth: AuthConfig {
                backend: AuthBackend::Env,
            },
            workspace: Some("acme".to_owned()),
            collapsed_sections: vec!["channels".to_owned()],
            hide_muted: true,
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

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn config_writes_refuse_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("kerm-chat-cfg-bad-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        let paths = KermPaths::from_dir(dir.clone(), false);
        let original = "[meet]\nnick = \"Alice\"\n[chat\nbroken = true\n";
        std::fs::write(paths.config_path(), original)?;

        let store = ConfigStore {
            paths: paths.clone(),
        };
        assert!(store.save_service_config(&UserConfig::default()).is_err());
        assert!(
            store
                .update_ui_preferences(|ui| ui.theme = "tokyo".to_owned())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn saving_chat_settings_preserves_concurrent_ui_theme_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-chat-cfg-shared-ui-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        let store = ConfigStore {
            paths: paths.clone(),
        };

        // 1. Chat loads initial config (default theme = Charm).
        let mut chat_cfg = store.load_config();
        assert_eq!(chat_cfg.ui.theme, "charm");

        // 2. Another app (e.g. kerm-meet) persists a theme change to [ui] in the same config.toml.
        UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo".to_owned())?;

        // 3. Chat saves a service-only sidebar setting from its earlier loaded UserConfig.
        chat_cfg.collapsed_sections = vec!["DRAFTS".to_owned()];
        store.save_service_config(&chat_cfg)?;

        // 4. Reloading config.toml must preserve both the external theme change and Chat's setting.
        let reloaded = store.load_config();
        std::fs::remove_dir_all(dir)?;
        assert_eq!(reloaded.ui.theme, "tokyo");
        assert_eq!(reloaded.collapsed_sections, vec!["DRAFTS".to_owned()]);
        Ok(())
    }

    #[test]
    fn updating_mouse_capture_preserves_concurrent_ui_theme_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-chat-cfg-shared-mouse-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        let store = ConfigStore {
            paths: paths.clone(),
        };

        // Meet persists theme = "tokyo".
        UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo".to_owned())?;

        // Chat toggles mouse_capture = false via update_ui_preferences.
        let updated = store.update_ui_preferences(|ui| ui.mouse_capture = false)?;
        assert_eq!(updated.theme, "tokyo");
        assert!(!updated.mouse_capture);

        let reloaded = store.load_config();
        std::fs::remove_dir_all(dir)?;
        assert_eq!(reloaded.ui.theme, "tokyo");
        assert!(!reloaded.ui.mouse_capture);
        Ok(())
    }

    #[test]
    fn default_notifications_are_omitted_from_serialized_config()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-chat-cfg-notify-default-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        let store = ConfigStore {
            paths: paths.clone(),
        };
        store.save_service_config(&UserConfig::default())?;
        let raw = std::fs::read_to_string(paths.config_path())?;
        assert!(!raw.contains("notifications"));
        assert_eq!(
            store.load_config().notifications,
            NotificationConfig::default()
        );
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn save_auth_backend_updates_auth_section_preserving_other_sections()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-chat-cfg-auth-backend-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let paths = KermPaths::from_dir(dir.clone(), false);
        let store = ConfigStore { paths };
        let cfg = UserConfig {
            workspace: Some("acme".to_owned()),
            ..UserConfig::default()
        };
        store.save_service_config(&cfg)?;
        store.save_auth_backend(AuthBackend::Env)?;
        assert_eq!(store.load_config().auth.backend, AuthBackend::Env);

        store.save_auth_backend(AuthBackend::Auto)?;
        let reloaded = store.load_config();
        std::fs::remove_dir_all(dir)?;
        assert_eq!(reloaded.auth.backend, AuthBackend::Auto);
        assert_eq!(reloaded.workspace.as_deref(), Some("acme"));
        Ok(())
    }
}
