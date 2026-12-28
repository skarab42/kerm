//! Persistent `kerm-meet` configuration backed by `<config_dir>/kerm/config.toml`.

use color_eyre::Result;
use kerm_core::{KermPaths, parse_toml_section, write_toml_section};
use kerm_tui::{TuiPreferences, UiConfigStore, UiPreferences};
use serde::{Deserialize, Serialize};

const SERVICE_ID: &str = "meet";
const MAX_RECENT_ROOMS: usize = 8;

/// Notification trigger level persisted under `[meet.notifications]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub(crate) enum MeetNotifyMode {
    /// Never emit desktop/terminal notifications or bell alerts.
    #[default]
    Off = 0,
    /// Notify on incoming room chat messages while the terminal is unfocused.
    Chat = 1,
    /// Notify on incoming room chat messages and participant joins while unfocused.
    All = 2,
}

impl MeetNotifyMode {
    const ALL: [Self; 3] = [Self::Off, Self::Chat, Self::All];
    const NAMES: [&str; 3] = ["off", "chat", "all"];

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    const fn is_default(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// Returns the canonical lowercase config/CLI string for this mode.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// Returns the 0-based radio index (`0..=2`) for the `/notify` settings modal.
    #[must_use]
    pub(crate) const fn as_index(self) -> usize {
        self as usize
    }

    /// Parses a `/notify` argument (`off`, `chat`, `all`) case-insensitively.
    #[must_use]
    pub(crate) fn parse_arg(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str().eq_ignore_ascii_case(trimmed))
    }
}

/// Persistent notification preferences stored under `[meet.notifications]` in `config.toml`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "TOML notification preference flags persisted in config.toml"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MeetNotificationConfig {
    /// Trigger level (`off` by default).
    #[serde(default, skip_serializing_if = "MeetNotifyMode::is_default")]
    pub(crate) mode: MeetNotifyMode,
    /// Emit desktop or terminal OSC notifications when `mode != Off` (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub(crate) desktop: bool,
    /// Ring the terminal bell (`\x07`) when `mode != Off` (default `false`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) bell: bool,
    /// Show dynamic `OSC 0` room & unread badge in the terminal tab title (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub(crate) title_badge: bool,
    /// Include sender/nick snippet in desktop/terminal alerts (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub(crate) preview: bool,
}

impl Default for MeetNotificationConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl MeetNotificationConfig {
    /// Default opt-in notification preferences (`mode = Off`, `title_badge = true`).
    pub(crate) const DEFAULT: Self = Self {
        mode: MeetNotifyMode::Off,
        desktop: true,
        bell: false,
        title_badge: true,
        preview: true,
    };

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    fn is_default(&self) -> bool {
        *self == Self::DEFAULT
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

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T signature"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// Persistent user preferences for `kerm-meet` (`[ui]` + `[tui]` + `[meet]` sections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MeetConfig {
    /// Shared `[ui]` preferences (theme, locale, and update check cadence).
    pub(crate) ui: UiPreferences,
    /// Shared `[tui]` preferences (keymap and terminal mouse capture).
    pub(crate) tui: TuiPreferences,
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
    /// Notification preferences persisted under `[meet.notifications]`.
    pub(crate) notifications: MeetNotificationConfig,
}

impl Default for MeetConfig {
    fn default() -> Self {
        Self {
            ui: UiPreferences::default(),
            tui: TuiPreferences::default(),
            nick: default_nick(),
            recent_rooms: Vec::new(),
            audio_input: None,
            audio_output: None,
            camera_device: None,
            notifications: MeetNotificationConfig::default(),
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
    #[serde(default, skip_serializing_if = "MeetNotificationConfig::is_default")]
    notifications: MeetNotificationConfig,
}

/// Manages `<config_dir>/kerm/config.toml` while preserving unrelated service sections (`[chat]`, etc.).
#[derive(Debug, Clone)]
pub(crate) struct ConfigStore {
    paths: KermPaths,
    isolated: bool,
}

impl ConfigStore {
    /// Resolves the OS-appropriate `kerm` configuration directory.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::with_isolation(KermPaths::resolve(), false)
    }

    /// Builds an isolated store backed by `paths` that never touches the OS keyring or CWD `./.env`.
    #[must_use]
    pub(crate) const fn isolated(paths: KermPaths) -> Self {
        Self::with_isolation(paths, true)
    }

    /// Returns `true` when this store was created via [`Self::isolated`].
    #[must_use]
    pub(crate) const fn is_isolated(&self) -> bool {
        self.isolated
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn from_paths(paths: KermPaths) -> Self {
        Self::with_isolation(paths, false)
    }

    const fn with_isolation(paths: KermPaths, isolated: bool) -> Self {
        Self { paths, isolated }
    }

    /// Returns the path to the shared `keymaps/` directory.
    #[must_use]
    pub(crate) fn keymaps_dir(&self) -> std::path::PathBuf {
        kerm_tui::keymaps_dir(&self.paths)
    }

    /// Returns the path to the shared custom themes directory (`<config_dir>/kerm/themes`).
    #[must_use]
    pub(crate) fn themes_dir(&self) -> std::path::PathBuf {
        self.paths.themes_dir()
    }

    /// Returns `true` when `[meet] nick` is explicitly persisted and non-empty in `config.toml`.
    #[must_use]
    pub(crate) fn has_persisted_nick(&self) -> bool {
        let table = self.paths.load_config_table_or_default();
        let meet: MeetSection = parse_toml_section(&table, SERVICE_ID);
        meet.nick.is_some_and(|n| !n.trim().is_empty())
    }

    /// Loads `[ui]`, `[tui]`, and `[meet]` from `<config_dir>/kerm/config.toml`.
    #[must_use]
    pub(crate) fn load_config(&self) -> MeetConfig {
        let table = self.paths.load_config_table_or_default();
        let ui = UiPreferences::load_from_table(&table);
        let tui = TuiPreferences::load_from_table(&table);
        let meet: MeetSection = parse_toml_section(&table, SERVICE_ID);

        MeetConfig {
            ui,
            tui,
            nick: meet
                .nick
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(default_nick),
            recent_rooms: meet.recent_rooms,
            audio_input: meet.audio_input.filter(|s| !s.trim().is_empty()),
            audio_output: meet.audio_output.filter(|s| !s.trim().is_empty()),
            camera_device: meet.camera_device.filter(|s| !s.trim().is_empty()),
            notifications: meet.notifications,
        }
    }

    /// Persists `[meet]` settings to `<config_dir>/kerm/config.toml`, leaving `[ui]`, `[auth]`,
    /// and any other service sections (e.g. `[chat]`) untouched.
    pub(crate) fn save_service_config(&self, config: &MeetConfig) -> Result<()> {
        let mut table = self.paths.load_toml_table()?;
        let meet = MeetSection {
            nick: Some(config.nick.clone()),
            recent_rooms: config.recent_rooms.clone(),
            audio_input: config.audio_input.clone(),
            audio_output: config.audio_output.clone(),
            camera_device: config.camera_device.clone(),
            notifications: config.notifications,
        };

        write_toml_section(&mut table, SERVICE_ID, &meet)?;

        self.paths.save_toml_table(&table)?;
        Ok(())
    }

    /// Prepends `room` to `recent_rooms` (deduplicated, capped at 8) and saves `[meet]`.
    pub(crate) fn record_recent_room(&self, config: &mut MeetConfig, room: &str) -> Result<()> {
        push_recent_room(&mut config.recent_rooms, room);
        self.save_service_config(config)
    }
}

impl UiConfigStore for ConfigStore {
    fn kerm_paths(&self) -> &KermPaths {
        &self.paths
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
    use kerm_tui::{TuiConfigStore, TuiPreferences, UiConfigStore, UiPreferences};
    use tempfile::TempDir;

    use super::{ConfigStore, MeetConfig, MeetNotificationConfig, MeetNotifyMode};

    fn test_store() -> Result<(TempDir, KermPaths, ConfigStore), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(dir.path().to_path_buf(), false);
        let store = ConfigStore {
            paths: paths.clone(),
            isolated: false,
        };
        Ok((dir, paths, store))
    }

    #[test]
    fn meet_config_roundtrips_and_preserves_chat_section() -> Result<(), Box<dyn std::error::Error>>
    {
        let (_dir, paths, store) = test_store()?;

        let mut initial = toml::Table::new();
        let mut chat = toml::Table::new();
        chat.insert(
            "workspace".to_owned(),
            toml::Value::String("acme".to_owned()),
        );
        initial.insert("chat".to_owned(), toml::Value::Table(chat));
        paths.save_toml_table(&initial)?;
        let expected_ui = UiPreferences {
            theme: "tokyo-night".to_owned(),
            lang: Some("fr".to_owned()),
            update_check: kerm_core::UpdateCheckFrequency::Daily,
            reduced_motion: false,
            theme_auto: true,
        };
        store.update_ui_preferences(|ui| *ui = expected_ui.clone())?;
        let terminal_prefs = TuiPreferences {
            keymap: "vim".to_owned(),
            mouse_capture: false,
        };
        store.update_tui_preferences(|tui| *tui = terminal_prefs.clone())?;

        let mut cfg = MeetConfig {
            ui: expected_ui,
            tui: terminal_prefs,
            nick: "Alice".to_owned(),
            recent_rooms: Vec::new(),
            audio_input: Some("USB Mic".to_owned()),
            audio_output: Some("Studio Headphones".to_owned()),
            camera_device: Some("HD Webcam".to_owned()),
            notifications: MeetNotificationConfig {
                mode: MeetNotifyMode::All,
                desktop: true,
                bell: true,
                title_badge: false,
                preview: false,
            },
        };
        store.record_recent_room(&mut cfg, "standup-dev")?;

        let decoded = store.load_config();
        assert_eq!(decoded, cfg);
        assert!(paths.load_toml_table()?.contains_key("chat"));

        Ok(())
    }

    #[test]
    fn config_writes_refuse_to_clobber_malformed_toml() -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;
        let original = "[chat]\nworkspace = \"acme\"\n[meet\nnick = \"Alice\"\n";
        std::fs::write(paths.config_path(), original)?;
        assert!(store.save_service_config(&MeetConfig::default()).is_err());
        assert!(
            store
                .update_ui_preferences(|ui| ui.theme = "laurent".to_owned())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(paths.config_path())?, original);

        Ok(())
    }

    #[test]
    fn saving_meet_settings_preserves_concurrent_ui_theme_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;

        // 1. Meet loads initial config (default theme = Kerm).
        let mut meet_cfg = store.load_config();
        assert_eq!(meet_cfg.ui.theme, "kerm");

        // 2. Chat persists a theme change in [ui] of the same config.toml.
        UiPreferences::update_in_config(&paths, |ui| ui.theme = "laurent".to_owned())?;

        // 3. Meet saves recent_rooms and audio_input from its earlier loaded MeetConfig.
        meet_cfg.audio_input = Some("USB Mic".to_owned());
        store.record_recent_room(&mut meet_cfg, "standup-dev")?;

        // 4. Reloading config.toml must preserve Chat's theme along with Meet's settings.
        let reloaded = store.load_config();
        assert_eq!(reloaded.ui.theme, "laurent");
        assert_eq!(reloaded.recent_rooms, vec!["standup-dev".to_owned()]);
        assert_eq!(reloaded.audio_input.as_deref(), Some("USB Mic"));
        Ok(())
    }

    #[test]
    fn default_notifications_are_omitted_from_serialized_toml()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, paths, store) = test_store()?;

        let mut cfg = MeetConfig::default();
        store.save_service_config(&cfg)?;
        let raw_default = std::fs::read_to_string(paths.config_path())?;
        assert!(
            !raw_default.contains("notifications"),
            "default notifications must be omitted, got:\n{raw_default}"
        );

        cfg.notifications = MeetNotificationConfig {
            mode: MeetNotifyMode::Chat,
            desktop: true,
            bell: true,
            title_badge: true,
            preview: false,
        };
        store.save_service_config(&cfg)?;
        let raw_custom = std::fs::read_to_string(paths.config_path())?;
        assert!(raw_custom.contains("[meet.notifications]"));
        assert!(raw_custom.contains("mode = \"chat\""));
        assert!(raw_custom.contains("bell = true"));
        assert!(raw_custom.contains("preview = false"));
        assert_eq!(store.load_config().notifications, cfg.notifications);
        assert_eq!(
            MeetNotifyMode::parse_arg("CHAT"),
            Some(MeetNotifyMode::Chat)
        );
        assert_eq!(MeetNotifyMode::Chat.as_str(), "chat");
        assert_eq!(MeetNotifyMode::parse_arg("invalid"), None);

        Ok(())
    }
}
