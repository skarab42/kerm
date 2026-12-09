//! Persistent `kerm-chat` configuration (backed by `<config_dir>/kerm/config.toml`) and secrets.

use std::{fs, io, path::PathBuf};

use color_eyre::Result;
pub(crate) use kerm_core::shorten_path_display;
use kerm_core::{
    AuthConfig, BearerToken, KermPaths, SecretStore, UiConfig,
    fs_security::{restrict_dir_permissions, write_secret_file},
};
use kerm_tui::ThemePreset;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tracing::warn;

const SERVICE_ID: &str = "chat";

/// Persistent user preferences for `kerm-chat` (merged across `[ui]`, `[auth]`, and `[chat]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UserConfig {
    /// Selected built-in UI theme (stored under `[ui]`).
    pub(crate) theme: ThemePreset,
    /// Optional preferred UI locale (`en` or `fr`, stored under `[ui]`).
    pub(crate) lang: Option<String>,
    /// Shared authentication backend configuration (stored under `[auth]`).
    pub(crate) auth: AuthConfig,
    /// Optional preferred default workspace subdomain (stored under `[chat]`).
    pub(crate) workspace: Option<String>,
    /// Sidebar section IDs currently collapsed by the user (stored under `[chat]`).
    pub(crate) collapsed_sections: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChatSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    collapsed_sections: Vec<String>,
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
        let path = self.paths.history_path(SERVICE_ID);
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
            .filter(|line| line.starts_with('/') && !line.starts_with("//"))
            .map(str::to_owned)
            .collect()
    }

    /// Persists slash-command history to `<config_dir>/kerm/chat-history` (`0600` on Unix).
    pub(crate) fn save_command_history(&self, commands: &[String]) -> Result<()> {
        if !self.paths.allow_secret_persistence() {
            return Ok(());
        }
        fs::create_dir_all(self.paths.config_dir())?;
        restrict_dir_permissions(self.paths.config_dir())?;
        let content = if commands.is_empty() {
            String::new()
        } else {
            format!("{}\n", commands.join("\n"))
        };
        write_secret_file(&self.paths.history_path(SERVICE_ID), &content)?;
        Ok(())
    }

    /// Loads `[ui]`, `[auth]`, and `[chat]` from `<config_dir>/kerm/config.toml`.
    #[must_use]
    pub(crate) fn load_config(&self) -> UserConfig {
        let table = match self.paths.load_toml_table() {
            Ok(table) => table,
            Err(err) => {
                warn!(
                    path = %self.paths.config_path().display(),
                    error = %err,
                    "failed to load config.toml; using defaults"
                );
                toml::Table::new()
            }
        };
        let ui: UiConfig = parse_section(&table, "ui");
        let auth: AuthConfig = parse_section(&table, "auth");
        let chat: ChatSection = parse_section(&table, SERVICE_ID);

        UserConfig {
            theme: ui
                .theme
                .as_deref()
                .and_then(ThemePreset::parse_name)
                .unwrap_or_default(),
            lang: ui.lang,
            auth,
            workspace: chat.workspace,
            collapsed_sections: chat.collapsed_sections,
        }
    }

    /// Persists `[ui]`, `[auth]`, and `[chat]` to `<config_dir>/kerm/config.toml`,
    /// preserving any other service sections (e.g. `[meet]`, `[drive]`).
    pub(crate) fn save_config(&self, config: &UserConfig) -> Result<()> {
        let mut table = self.paths.load_toml_table()?;
        let ui = UiConfig {
            theme: Some(config.theme.as_str().to_owned()),
            lang: config.lang.clone(),
        };
        let chat = ChatSection {
            workspace: config.workspace.clone(),
            collapsed_sections: config.collapsed_sections.clone(),
        };

        table.insert("ui".to_owned(), toml::Value::try_from(ui)?);
        table.insert("auth".to_owned(), toml::Value::try_from(&config.auth)?);
        table.insert(SERVICE_ID.to_owned(), toml::Value::try_from(chat)?);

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

fn parse_section<T: DeserializeOwned + Default>(table: &toml::Table, section: &str) -> T {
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

#[cfg(test)]
mod tests {
    use kerm_core::{AuthBackend, AuthConfig, KermPaths};
    use kerm_tui::ThemePreset;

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
            theme: ThemePreset::Laurent,
            lang: Some("fr".to_owned()),
            auth: AuthConfig {
                backend: AuthBackend::Env,
            },
            workspace: Some("acme".to_owned()),
            collapsed_sections: vec!["channels".to_owned()],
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
