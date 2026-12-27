//! Persistent `kerm-chat` configuration (backed by `<config_dir>/kerm/config.toml`) and secrets.

use std::path::PathBuf;

use kerm_app::{UiConfigStore, UiPreferences};
use kerm_core::{
    AuthBackend, AuthConfig, BearerToken, ClearTokenReport, CoreError, KermPaths, SECTION_AUTH,
    SecretStore, merge_toml_section, parse_toml_section, replace_toml_subsection,
    write_toml_section,
};
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "chat";

/// Notification trigger level persisted under `[chat.notifications]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    /// Never emit desktop/terminal notifications or bell alerts.
    #[default]
    Off,
    /// Notify on DMs, group messages, and direct/channel mentions (`@user`, `@all`, `@here`, `@channel`).
    Mentions,
    /// Notify on every incoming message in non-muted channels.
    All,
}

impl NotifyMode {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    const fn is_default(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// Returns the canonical lowercase TOML/config representation (`off`, `mentions`, `all`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        use NotifyMode::{All, Mentions, Off};
        match self {
            Off => "off",
            Mentions => "mentions",
            All => "all",
        }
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
    /// Whether the `MUTED` sidebar section is hidden entirely (stored under `[chat]`).
    pub hide_muted: bool,
    /// Notification and tab-title badge settings (stored under `[chat.notifications]`).
    pub notifications: NotificationConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChatSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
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

#[cfg(test)]
mod tests {
    use kerm_app::{UiConfigStore, UiPreferences};
    use kerm_core::{AuthBackend, AuthConfig, KermPaths, SECTION_AUTH, write_toml_section};
    use tempfile::TempDir;

    use super::{ConfigStore, NotificationConfig, NotifyMode, UserConfig};

    fn test_store() -> Result<(TempDir, KermPaths, ConfigStore), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(dir.path().to_path_buf(), false);
        Ok((dir, paths.clone(), ConfigStore::from_paths(paths)))
    }

    #[test]
    fn hierarchical_config_roundtrips_and_preserves_other_services()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;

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
        let expected_ui = UiPreferences {
            theme: "laurent".to_owned(),
            lang: Some("fr".to_owned()),
            ..UiPreferences::default()
        };
        store.update_ui_preferences(|ui| *ui = expected_ui.clone())?;

        let cfg = UserConfig {
            ui: expected_ui,
            auth: AuthConfig {
                backend: AuthBackend::Env,
            },
            workspace: Some("acme".to_owned()),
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

        Ok(())
    }

    #[test]
    fn config_writes_refuse_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;
        let original = "[meet]\nnick = \"Alice\"\n[chat\nbroken = true\n";
        std::fs::write(paths.config_path(), original)?;
        assert!(store.save_service_config(&UserConfig::default()).is_err());
        assert!(
            store
                .update_ui_preferences(|ui| ui.theme = "tokyo-night".to_owned())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

        Ok(())
    }

    #[test]
    fn saving_chat_settings_preserves_concurrent_ui_theme_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;

        // 1. Chat loads initial config (default theme = Kerm).
        let mut chat_cfg = store.load_config();
        assert_eq!(chat_cfg.ui.theme, "kerm");

        // 2. Another app (e.g. kerm-meet) persists a theme change to [ui] in the same config.toml.
        UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo-night".to_owned())?;

        // 3. Chat saves a service-only setting from its earlier loaded UserConfig.
        chat_cfg.hide_muted = true;
        store.save_service_config(&chat_cfg)?;

        // 4. Reloading config.toml must preserve both the external theme change and Chat's setting.
        let reloaded = store.load_config();
        assert_eq!(reloaded.ui.theme, "tokyo-night");
        assert!(reloaded.hide_muted);
        Ok(())
    }

    #[test]
    fn updating_update_check_preserves_concurrent_ui_theme_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;

        // Meet persists theme = "tokyo-night".
        UiPreferences::update_in_config(&paths, |ui| ui.theme = "tokyo-night".to_owned())?;

        // Chat updates update_check = Weekly via update_ui_preferences.
        let updated = store.update_ui_preferences(|ui| {
            ui.update_check = kerm_core::UpdateCheckFrequency::Weekly;
        })?;
        assert_eq!(updated.theme, "tokyo-night");
        assert_eq!(
            updated.update_check,
            kerm_core::UpdateCheckFrequency::Weekly
        );

        let reloaded = store.load_config();
        assert_eq!(reloaded.ui.theme, "tokyo-night");
        assert_eq!(
            reloaded.ui.update_check,
            kerm_core::UpdateCheckFrequency::Weekly
        );
        Ok(())
    }

    #[test]
    fn default_notifications_are_omitted_from_serialized_config()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;
        store.save_service_config(&UserConfig::default())?;
        let raw = std::fs::read_to_string(paths.config_path())?;
        assert!(!raw.contains("notifications"));
        assert_eq!(
            store.load_config().notifications,
            NotificationConfig::default()
        );
        Ok(())
    }

    #[test]
    fn save_auth_backend_updates_auth_section_preserving_other_sections()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, _paths, store) = test_store()?;
        let cfg = UserConfig {
            workspace: Some("acme".to_owned()),
            ..UserConfig::default()
        };
        store.save_service_config(&cfg)?;
        store.save_auth_backend(AuthBackend::Env)?;
        assert_eq!(store.load_config().auth.backend, AuthBackend::Env);

        store.save_auth_backend(AuthBackend::Auto)?;
        let reloaded = store.load_config();
        assert_eq!(reloaded.auth.backend, AuthBackend::Auto);
        assert_eq!(reloaded.workspace.as_deref(), Some("acme"));
        Ok(())
    }

    #[test]
    fn notify_mode_as_str_matches_canonical_values() {
        assert_eq!(NotifyMode::Off.as_str(), "off");
        assert_eq!(NotifyMode::Mentions.as_str(), "mentions");
        assert_eq!(NotifyMode::All.as_str(), "all");
    }

    #[test]
    fn update_notifications_roundtrips_resets_defaults_and_preserves_other_sections()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;
        let seed = concat!(
            "[ui]\ntheme = \"tokyo-night\"\nlang = \"fr\"\n\n",
            "[other]\nscale = 1.15\n\n",
            "[custom]\nwidth = 280.0\n\n",
            "[meet]\nnick = \"Alice\"\n\n",
            "[chat]\nworkspace = \"acme\"\nhide_muted = true\ncustom_flag = \"keep\"\n"
        );
        std::fs::write(paths.config_path(), seed)?;

        let updated = store.update_notifications(|cfg| {
            cfg.mode = NotifyMode::All;
            cfg.desktop = false;
            cfg.bell = true;
            cfg.preview = false;
            cfg.title_badge = false;
        })?;
        assert_eq!(store.load_config().notifications, updated);

        // Reset one field back to default while keeping others non-default.
        store.update_notifications(|cfg| {
            cfg.bell = false;
            cfg.desktop = true;
        })?;
        let partial = store.load_config().notifications;
        assert_eq!(partial.mode, NotifyMode::All);
        assert!(partial.desktop);
        assert!(!partial.bell);
        assert!(!partial.preview);
        assert!(!partial.title_badge);

        // Reset everything back to defaults: stale [chat.notifications] keys must be removed.
        store.update_notifications(|cfg| *cfg = NotificationConfig::default())?;
        let reloaded = store.load_config();
        assert_eq!(reloaded.notifications, NotificationConfig::default());
        assert_eq!(reloaded.ui.theme, "tokyo-night");
        assert_eq!(reloaded.ui.lang.as_deref(), Some("fr"));
        assert_eq!(reloaded.workspace.as_deref(), Some("acme"));
        assert!(reloaded.hide_muted);

        let raw_table = paths.load_toml_table()?;
        assert!(raw_table.contains_key("other"));
        assert!(raw_table.contains_key("custom"));
        assert!(raw_table.contains_key("meet"));
        let chat_table = raw_table
            .get("chat")
            .and_then(toml::Value::as_table)
            .ok_or("missing [chat] table")?;
        assert!(!chat_table.contains_key("notifications"));
        assert_eq!(
            chat_table.get("custom_flag").and_then(toml::Value::as_str),
            Some("keep")
        );
        Ok(())
    }

    #[test]
    fn isolated_config_store_never_touches_keyring_even_with_keyring_or_auto_backend()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(dir.path().to_path_buf(), true);
        let store = ConfigStore::isolated(paths.clone());

        // Even when config.toml requests Keyring or Auto, isolated store writes/clears only .env.
        store.save_auth_backend(AuthBackend::Keyring)?;
        let token = kerm_core::BearerToken::parse("isolated-chat-token")?;
        store.save_token_with_backend(AuthBackend::Keyring, &token)?;
        assert!(
            std::fs::read_to_string(paths.env_path())?
                .contains("KERM_API_TOKEN=isolated-chat-token")
        );

        store.save_auth_backend(AuthBackend::Auto)?;
        let report = store.clear_token()?;
        assert!(!report.cleared_keyring);
        assert!(report.cleared_env_file);
        assert!(!paths.env_path().exists());

        Ok(())
    }
}
