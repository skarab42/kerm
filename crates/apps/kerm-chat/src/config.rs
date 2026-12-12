//! Persistent `kerm-chat` configuration (backed by `<config_dir>/kerm/config.toml`) and secrets.

use std::path::PathBuf;

use color_eyre::Result;
use kerm_core::{
    AuthConfig, BearerToken, KermPaths, SECTION_AUTH, SecretStore, parse_toml_section,
    write_toml_section,
};
use kerm_tui::UiPreferences;
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "chat";

/// Persistent user preferences for `kerm-chat` (merged across `[ui]`, `[auth]`, and `[chat]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UserConfig {
    /// Shared `[ui]` preferences (theme and locale).
    pub(crate) ui: UiPreferences,
    /// Shared authentication backend configuration (stored under `[auth]`).
    pub(crate) auth: AuthConfig,
    /// Optional preferred default workspace subdomain (stored under `[chat]`).
    pub(crate) workspace: Option<String>,
    /// Sidebar section IDs currently collapsed by the user (stored under `[chat]`).
    pub(crate) collapsed_sections: Vec<String>,
    /// Whether the `MUTED` sidebar section is hidden entirely (stored under `[chat]`).
    pub(crate) hide_muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChatSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    collapsed_sections: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    hide_muted: bool,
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
pub(crate) struct ConfigStore {
    paths: KermPaths,
}

impl ConfigStore {
    /// Resolves the OS-appropriate `kerm` configuration directory.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            paths: KermPaths::resolve(),
        }
    }

    /// Returns the path to `<config_dir>/kerm/.env`.
    #[must_use]
    pub(crate) fn env_path(&self) -> PathBuf {
        self.paths.env_path()
    }

    /// Loads persisted slash commands from `<config_dir>/kerm/chat-history`.
    #[must_use]
    pub(crate) fn load_command_history(&self) -> Vec<String> {
        self.paths.load_command_history(SERVICE_ID)
    }

    /// Persists slash-command history to `<config_dir>/kerm/chat-history` (`0600` on Unix).
    pub(crate) fn save_command_history(&self, commands: &[String]) -> Result<()> {
        self.paths.save_command_history(SERVICE_ID, commands)?;
        Ok(())
    }

    /// Loads `[ui]`, `[auth]`, and `[chat]` from `<config_dir>/kerm/config.toml`.
    #[must_use]
    pub(crate) fn load_config(&self) -> UserConfig {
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
        }
    }

    /// Persists `[ui]`, `[auth]`, and `[chat]` to `<config_dir>/kerm/config.toml`,
    /// preserving any other service sections (e.g. `[meet]`, `[drive]`).
    pub(crate) fn save_config(&self, config: &UserConfig) -> Result<()> {
        let mut table = self.paths.load_toml_table()?;
        let chat = ChatSection {
            workspace: config.workspace.clone(),
            collapsed_sections: config.collapsed_sections.clone(),
            hide_muted: config.hide_muted,
        };

        config.ui.write_to_table(&mut table)?;
        write_toml_section(&mut table, SECTION_AUTH, &config.auth)?;
        write_toml_section(&mut table, SERVICE_ID, &chat)?;

        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Resolves the API token for `chat` via `kerm-core`'s hierarchical [`SecretStore`].
    #[must_use]
    pub(crate) fn resolve_token(&self) -> Option<String> {
        let auth = self.load_config().auth;
        SecretStore::new(self.paths.clone(), auth.backend).resolve_token(SERVICE_ID)
    }

    /// Saves the API token using the configured [`SecretStore`] backend without leaving a stale
    /// `KERM_CHAT_API_TOKEN` shadowing it on restart.
    pub(crate) fn save_token(&self, token: &BearerToken) -> Result<()> {
        let auth = self.load_config().auth;
        SecretStore::new(self.paths.clone(), auth.backend)
            .save_token_for_service(SERVICE_ID, token)?;
        Ok(())
    }
}

#[cfg(test)]
impl ConfigStore {
    pub(crate) fn in_test_directory(dir: PathBuf) -> Self {
        Self {
            paths: KermPaths::from_dir(dir, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use kerm_core::{AuthBackend, AuthConfig, KermPaths};
    use kerm_tui::{ThemePreset, UiPreferences};

    use super::{ConfigStore, UserConfig};

    #[test]
    fn hierarchical_config_roundtrips_and_preserves_other_services()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("kerm-chat-cfg-test-{}", std::process::id()));
        let paths = KermPaths::from_dir(dir.clone(), false);

        let mut initial = toml::Table::new();
        let mut meet = toml::Table::new();
        meet.insert("default_calendar_id".to_owned(), toml::Value::Integer(42));
        initial.insert("meet".to_owned(), toml::Value::Table(meet));
        paths.save_toml_table(&initial)?;

        let store = ConfigStore {
            paths: paths.clone(),
        };
        let cfg = UserConfig {
            ui: UiPreferences {
                theme: ThemePreset::Laurent,
                lang: Some("fr".to_owned()),
                mouse_capture: false,
            },
            auth: AuthConfig {
                backend: AuthBackend::Env,
            },
            workspace: Some("acme".to_owned()),
            collapsed_sections: vec!["channels".to_owned()],
            hide_muted: true,
        };
        store.save_config(&cfg)?;

        let decoded = store.load_config();
        assert_eq!(decoded, cfg);

        let raw_table = paths.load_toml_table()?;
        assert!(raw_table.contains_key("meet"));

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn save_config_refuses_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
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
        assert!(store.save_config(&UserConfig::default()).is_err());
        assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
