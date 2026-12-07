//! Persistent user configuration (`config.toml`) and `.env` token resolution.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use color_eyre::{Result, eyre::eyre};
use directories::{BaseDirs, ProjectDirs};
use kchat_api::BearerToken;
use serde::{Deserialize, Serialize};

use crate::theme::ThemePreset;

/// Environment variable name holding the Infomaniak API token.
pub(crate) const TOKEN_ENV_VAR: &str = "IK_API_TOKEN";

/// Persistent user preferences stored in `<config_dir>/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UserConfig {
    /// Selected built-in UI theme.
    #[serde(default)]
    pub(crate) theme: ThemePreset,
    /// Optional preferred UI locale (`en` or `fr`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lang: Option<String>,
    /// Optional preferred default workspace subdomain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) workspace: Option<String>,
    /// Sidebar section IDs currently collapsed by the user (`favorites`, `channels`, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) collapsed_sections: Vec<String>,
}

/// Manages `<config_dir>/config.toml` and `<config_dir>/.env`.
#[derive(Debug, Clone)]
pub(crate) struct ConfigStore {
    dir: PathBuf,
    allow_secret_persistence: bool,
}

impl ConfigStore {
    /// Resolves the OS-appropriate user configuration directory (`%APPDATA%\kirck\config`,
    /// `~/.config/kirck`, etc.), falling back to `~/.kirck` or a non-secret temp dir.
    #[must_use]
    pub(crate) fn new() -> Self {
        if let Some(dirs) = ProjectDirs::from("", "", "kirck") {
            return Self {
                dir: dirs.config_dir().to_path_buf(),
                allow_secret_persistence: true,
            };
        }
        if let Some(base) = BaseDirs::new() {
            return Self {
                dir: base.home_dir().join(".kirck"),
                allow_secret_persistence: true,
            };
        }
        Self {
            dir: std::env::temp_dir().join("kirck-config"),
            allow_secret_persistence: false,
        }
    }

    /// Returns the path to `<config_dir>/config.toml`.
    #[must_use]
    pub(crate) fn config_path(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    /// Returns the path to `<config_dir>/.env`.
    #[must_use]
    pub(crate) fn env_path(&self) -> PathBuf {
        self.dir.join(".env")
    }

    /// Returns the path to `<config_dir>/history` (persisted slash commands only).
    #[must_use]
    pub(crate) fn history_path(&self) -> PathBuf {
        self.dir.join("history")
    }

    /// Loads persisted slash commands from `<config_dir>/history`, returning empty on error.
    #[must_use]
    pub(crate) fn load_command_history(&self) -> Vec<String> {
        let Ok(raw) = fs::read_to_string(self.history_path()) else {
            return Vec::new();
        };
        raw.lines()
            .map(str::trim)
            .filter(|line| line.starts_with('/') && !line.starts_with("//"))
            .map(str::to_owned)
            .collect()
    }

    /// Persists slash-command history to `<config_dir>/history` (`0600` on Unix).
    pub(crate) fn save_command_history(&self, commands: &[String]) -> Result<()> {
        if !self.allow_secret_persistence {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        restrict_dir_permissions(&self.dir)?;
        let content = if commands.is_empty() {
            String::new()
        } else {
            format!("{}\n", commands.join("\n"))
        };
        write_secret_file(&self.history_path(), &content)
    }

    /// Loads `config.toml` if present, returning [`UserConfig::default`] otherwise.
    #[must_use]
    pub(crate) fn load_config(&self) -> UserConfig {
        let Ok(raw) = fs::read_to_string(self.config_path()) else {
            return UserConfig::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    /// Persists `config` to `<config_dir>/config.toml`.
    pub(crate) fn save_config(&self, config: &UserConfig) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let serialized = toml::to_string_pretty(config)?;
        fs::write(self.config_path(), serialized)?;
        Ok(())
    }

    /// Resolves `IK_API_TOKEN` using precedence:
    /// 1. Existing process environment variable
    /// 2. Local `.env` in current working directory (`dotenvy`)
    /// 3. User `<config_dir>/.env`
    #[must_use]
    pub(crate) fn resolve_token(&self) -> Option<String> {
        let _ = dotenvy::dotenv();
        let _ = dotenvy::from_path(self.env_path());
        std::env::var(TOKEN_ENV_VAR)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    }

    /// Saves `IK_API_TOKEN=<token>` into `<config_dir>/.env` with `0600` permissions on Unix.
    pub(crate) fn save_token(&self, token: &BearerToken) -> Result<()> {
        if !self.allow_secret_persistence {
            return Err(eyre!(
                "refusing to persist API token into shared temporary directory"
            ));
        }
        fs::create_dir_all(&self.dir)?;
        restrict_dir_permissions(&self.dir)?;
        let env_path = self.env_path();
        let content = format!("{TOKEN_ENV_VAR}={}\n", token.expose_secret());
        write_secret_file(&env_path, &content)?;
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_dir_permissions(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches the unix signature for cross-platform callers"
)]
const fn restrict_dir_permissions(_dir: &Path) -> Result<()> {
    Ok(())
}

fn write_secret_file(path: &Path, content: &str) -> Result<()> {
    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(content.as_bytes())?;
    file.flush()?;
    Ok(())
}

/// Formats a filesystem path compactly for TUI display: replaces the user's home directory
/// with `~` and middle-truncates with `…` if it still exceeds `max_chars`.
#[must_use]
pub(crate) fn shorten_path_display(raw: &str, max_chars: usize) -> String {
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
    use super::{UserConfig, truncate_middle};
    use crate::theme::ThemePreset;

    #[test]
    fn user_config_roundtrips_toml() -> Result<(), toml::de::Error> {
        let cfg = UserConfig {
            theme: ThemePreset::Retro,
            lang: Some("fr".to_owned()),
            workspace: Some("acme".to_owned()),
            collapsed_sections: vec!["channels".to_owned()],
        };
        let encoded = toml::to_string_pretty(&cfg).unwrap_or_default();
        let decoded: UserConfig = toml::from_str(&encoded)?;
        assert_eq!(decoded, cfg);
        Ok(())
    }

    #[test]
    fn middle_truncates_long_paths_keeping_start_and_end() {
        let long = r"~\AppData\Roaming\kirck\config\very-long-subdir\.env";
        let short = truncate_middle(long, 30);
        assert_eq!(short.chars().count(), 30);
        assert!(short.starts_with(r"~\App"));
        assert!(short.ends_with(r"\.env"));
        assert!(short.contains('…'));
    }
}
