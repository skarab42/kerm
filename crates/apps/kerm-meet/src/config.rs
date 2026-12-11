//! Persistent `kerm-meet` configuration backed by `<config_dir>/kerm/config.toml`.

use color_eyre::Result;
use kerm_core::{KermPaths, parse_toml_section, write_toml_section};
use kerm_tui::UiPreferences;
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "meet";
const MAX_RECENT_ROOMS: usize = 8;

/// Persistent user preferences for `kerm-meet` (`[ui]` + `[meet]` sections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MeetConfig {
    /// Shared `[ui]` preferences (theme and locale).
    pub(crate) ui: UiPreferences,
    /// Display name shown in rooms (stored under `[meet]`).
    pub(crate) nick: String,
    /// Most recently joined room slugs (stored under `[meet]`).
    pub(crate) recent_rooms: Vec<String>,
    /// Preferred audio input (microphone) device name (`None` = OS default).
    pub(crate) audio_input: Option<String>,
    /// Preferred audio output (speaker/headphones) device name (`None` = OS default).
    pub(crate) audio_output: Option<String>,
    /// Preferred local webcam device name (`None` = OS default).
    pub(crate) camera_device: Option<String>,
}

impl Default for MeetConfig {
    fn default() -> Self {
        Self {
            ui: UiPreferences::default(),
            nick: default_nick(),
            recent_rooms: Vec::new(),
            audio_input: None,
            audio_output: None,
            camera_device: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct MeetSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nick: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_rooms: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audio_input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audio_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera_device: Option<String>,
}

/// Manages `<config_dir>/kerm/config.toml` while preserving unrelated service sections (`[chat]`, etc.).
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

    /// Loads `[ui]` and `[meet]` from `<config_dir>/kerm/config.toml`.
    #[must_use]
    pub(crate) fn load_config(&self) -> MeetConfig {
        let table = self.paths.load_config_table_or_default();
        let ui = UiPreferences::load_from_table(&table);
        let meet: MeetSection = parse_toml_section(&table, SERVICE_ID);

        MeetConfig {
            ui,
            nick: meet
                .nick
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(default_nick),
            recent_rooms: meet.recent_rooms,
            audio_input: meet.audio_input.filter(|s| !s.trim().is_empty()),
            audio_output: meet.audio_output.filter(|s| !s.trim().is_empty()),
            camera_device: meet.camera_device.filter(|s| !s.trim().is_empty()),
        }
    }

    /// Persists `[ui]` and `[meet]` to `<config_dir>/kerm/config.toml`, preserving other sections.
    pub(crate) fn save_config(&self, config: &MeetConfig) -> Result<()> {
        let mut table = self.paths.load_toml_table()?;
        let meet = MeetSection {
            nick: Some(config.nick.clone()),
            recent_rooms: config.recent_rooms.clone(),
            audio_input: config.audio_input.clone(),
            audio_output: config.audio_output.clone(),
            camera_device: config.camera_device.clone(),
        };

        config.ui.write_to_table(&mut table)?;
        write_toml_section(&mut table, SERVICE_ID, &meet)?;

        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Prepends `room` to `recent_rooms` (deduplicated, capped at 8) and saves.
    pub(crate) fn record_recent_room(&self, config: &mut MeetConfig, room: &str) -> Result<()> {
        push_recent_room(&mut config.recent_rooms, room);
        self.save_config(config)
    }
}

/// Deduplicates, prepends `room` at index `0`, and truncates `rooms` to [`MAX_RECENT_ROOMS`].
pub(crate) fn push_recent_room(rooms: &mut Vec<String>, room: &str) {
    rooms.retain(|r| r != room);
    rooms.insert(0, room.to_owned());
    rooms.truncate(MAX_RECENT_ROOMS);
}

fn default_nick() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "kerm-user".to_owned())
}

#[cfg(test)]
mod tests {
    use kerm_core::KermPaths;
    use kerm_tui::{ThemePreset, UiPreferences};

    use super::{ConfigStore, MeetConfig};

    #[test]
    fn meet_config_roundtrips_and_preserves_chat_section() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!("kerm-meet-cfg-test-{}", std::process::id()));
        let paths = KermPaths::from_dir(dir.clone(), false);

        let mut initial = toml::Table::new();
        let mut chat = toml::Table::new();
        chat.insert(
            "workspace".to_owned(),
            toml::Value::String("acme".to_owned()),
        );
        initial.insert("chat".to_owned(), toml::Value::Table(chat));
        paths.save_toml_table(&initial)?;

        let store = ConfigStore {
            paths: paths.clone(),
        };
        let mut cfg = MeetConfig {
            ui: UiPreferences {
                theme: ThemePreset::Tokyo,
                lang: Some("fr".to_owned()),
                mouse_capture: true,
            },
            nick: "Alice".to_owned(),
            recent_rooms: Vec::new(),
            audio_input: Some("USB Mic".to_owned()),
            audio_output: Some("Studio Headphones".to_owned()),
            camera_device: Some("HD Webcam".to_owned()),
        };
        store.record_recent_room(&mut cfg, "standup-dev")?;

        let decoded = store.load_config();
        assert_eq!(decoded, cfg);
        assert!(paths.load_toml_table()?.contains_key("chat"));

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn save_config_refuses_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("kerm-meet-cfg-bad-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        let paths = KermPaths::from_dir(dir.clone(), false);
        let original = "[chat]\nworkspace = \"acme\"\n[meet\nnick = \"Alice\"\n";
        std::fs::write(paths.config_path(), original)?;

        let store = ConfigStore {
            paths: paths.clone(),
        };
        assert!(store.save_config(&MeetConfig::default()).is_err());
        assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
