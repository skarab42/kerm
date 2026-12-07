//! Pure TEA application state for `kerm-meet`.

use kerm_meet_rt::{ConnectionState, JingleOffer, MediaFlags, Participant, RoomMessage};
use kerm_tui::{Theme, ThemePreset};

/// Active top-level screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    /// Pre-call lobby for entering or picking a room.
    Lobby,
    /// Active room with live participants, stage, and room chat.
    Room,
}

/// Active input field inside the Lobby screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LobbyField {
    /// Room slug or URL field.
    Room,
    /// Display name field.
    Nick,
    /// Recent rooms list.
    Recent,
}

/// Focused pane inside the active Room screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoomFocus {
    /// Room controls & participant list (`m`, `v`, `h`, `l`).
    Controls,
    /// In-room text chat composer.
    Chat,
}

/// Complete immutable-renderable state of `kerm-meet`.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) screen: Screen,
    pub(crate) theme_preset: ThemePreset,
    pub(crate) no_color: bool,
    pub(crate) theme: Theme,
    pub(crate) should_quit: bool,

    // Lobby fields
    pub(crate) lobby_field: LobbyField,
    pub(crate) room_input: String,
    pub(crate) nick_input: String,
    pub(crate) recent_rooms: Vec<String>,
    pub(crate) recent_selected: usize,

    // Active room state
    pub(crate) room_focus: RoomFocus,
    pub(crate) active_room: Option<String>,
    pub(crate) connection: ConnectionState,
    pub(crate) local_media: MediaFlags,
    pub(crate) participants: Vec<Participant>,
    pub(crate) messages: Vec<RoomMessage>,
    pub(crate) chat_input: String,
    pub(crate) jingle_offer: Option<JingleOffer>,

    // Transient status / error banner
    pub(crate) banner: Option<String>,
    pub(crate) spinner_frame: usize,
}

impl AppState {
    /// Creates an initial Lobby state seeded from persisted config.
    #[must_use]
    pub(crate) fn new(preset: ThemePreset, nick: String, recent_rooms: Vec<String>) -> Self {
        let no_color = Theme::env_no_color();
        Self {
            screen: Screen::Lobby,
            theme_preset: preset,
            no_color,
            theme: Theme::resolve(preset, no_color),
            should_quit: false,
            lobby_field: LobbyField::Room,
            room_input: String::new(),
            nick_input: nick,
            recent_rooms,
            recent_selected: 0,
            room_focus: RoomFocus::Controls,
            active_room: None,
            connection: ConnectionState::Disconnected,
            local_media: MediaFlags::default(),
            participants: Vec::new(),
            messages: Vec::new(),
            chat_input: String::new(),
            jingle_offer: None,
            banner: None,
            spinner_frame: 0,
        }
    }

    /// Returns `true` only while a connecting spinner needs periodic ticks (zero idle wakeups).
    #[must_use]
    pub(crate) const fn needs_tick(&self) -> bool {
        matches!(self.connection, ConnectionState::Connecting)
    }

    /// Applies a theme preset while preserving `NO_COLOR`.
    pub(crate) const fn set_theme(&mut self, preset: ThemePreset) {
        self.theme_preset = preset;
        self.theme = Theme::resolve(preset, self.no_color);
    }

    /// Inserts or updates a participant, keeping self first and others sorted by nick.
    pub(crate) fn upsert_participant(&mut self, participant: Participant) {
        if let Some(existing) = self
            .participants
            .iter_mut()
            .find(|p| p.endpoint_id == participant.endpoint_id)
        {
            *existing = participant;
        } else {
            self.participants.push(participant);
        }
        self.participants.sort_by(|a, b| {
            b.is_self
                .cmp(&a.is_self)
                .then_with(|| a.nick.to_lowercase().cmp(&b.nick.to_lowercase()))
        });
    }

    /// Removes a departed participant by endpoint ID.
    pub(crate) fn remove_participant(&mut self, endpoint_id: &str) {
        self.participants.retain(|p| p.endpoint_id != endpoint_id);
    }

    /// Resets room-scoped state when leaving back to the lobby.
    pub(crate) fn reset_room(&mut self) {
        self.screen = Screen::Lobby;
        self.room_focus = RoomFocus::Controls;
        self.active_room = None;
        self.connection = ConnectionState::Disconnected;
        self.local_media = MediaFlags::default();
        self.participants.clear();
        self.messages.clear();
        self.chat_input.clear();
        self.jingle_offer = None;
    }
}
