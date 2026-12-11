//! Pure TEA application state, composer helpers, and video stage resolution for `kerm-meet`.

mod overlays;
mod video;

use std::{cell::Cell, collections::HashMap};

use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, CameraDeviceStatus, VoiceState};
use kerm_meet_rt::{
    ConnectionState, ExtDiscoService, JingleOffer, MediaFlags, Participant, RoomMessage,
};
#[cfg(test)]
use kerm_tui::ComposerStyle;
use kerm_tui::{
    CompletionVisibility, GraphicsProtocol, InputHistory, SlashCompletion, Theme, ThemePickerState,
    ThemePreset,
};
use ratatui_textarea::TextArea;

pub(crate) use self::{
    overlays::{AudioPickerSection, AudioPickerState, CameraPickerState, LayoutRegions, Overlay},
    video::{SequencedFrame, VideoStageSource},
};

/// Active top-level screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    /// Pre-call lobby for entering or picking a room.
    Lobby,
    /// Active room with live participants, header, and room chat.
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
    /// Room controls & participant sidebar (`m`, `v`, `h`, `l`).
    Controls,
    /// In-room text chat composer (`ratatui-textarea`).
    Chat,
}

/// Complete renderable state of `kerm-meet`.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) screen: Screen,
    pub(crate) overlay: Overlay,
    pub(crate) theme_preset: ThemePreset,
    pub(crate) theme: Theme,
    pub(crate) graphics_protocol: GraphicsProtocol,
    pub(crate) should_quit: bool,
    pub(crate) session_generation: u64,
    pub(crate) voice_generation: u64,
    pub(crate) layout: Cell<LayoutRegions>,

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
    pub(crate) composer: TextArea<'static>,
    pub(crate) input_history: InputHistory,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) chat_scroll_offset: u16,
    pub(crate) unread_below: usize,
    pub(crate) jingle_offer: Option<JingleOffer>,
    pub(crate) extdisco: Vec<ExtDiscoService>,
    pub(crate) voice_state: VoiceState,
    pub(crate) audio_status: Option<AudioDeviceStatus>,
    pub(crate) camera_status: CameraDeviceStatus,
    pub(crate) audio_levels: AudioLevelSnapshot,
    pub(crate) dominant_speaker: Option<String>,
    pub(crate) video_enabled: bool,
    pub(crate) pinned_video_source: Option<VideoStageSource>,
    pub(crate) video_frames: HashMap<String, SequencedFrame>,
    pub(crate) local_video_frame: Option<SequencedFrame>,
    pub(crate) next_video_frame_seq: u64,
    pub(crate) preferred_input: Option<String>,
    pub(crate) preferred_output: Option<String>,
    pub(crate) preferred_camera: Option<String>,

    // Transient error toast & spinner
    pub(crate) banner: Option<String>,
    pub(crate) spinner_frame: usize,
}

impl AppState {
    /// Creates an initial Lobby state seeded from persisted config.
    #[must_use]
    pub(crate) fn new(preset: ThemePreset, nick: String, recent_rooms: Vec<String>) -> Self {
        let theme = Theme::resolve(preset, Theme::env_no_color());
        let graphics_protocol = GraphicsProtocol::detect(theme.monochrome);
        let placeholder = Self::composer_placeholder();
        let composer = kerm_tui::new_composer_textarea(&theme, &placeholder, false);
        Self {
            screen: Screen::Lobby,
            overlay: Overlay::None,
            theme_preset: preset,
            theme,
            graphics_protocol,
            should_quit: false,
            session_generation: 0,
            voice_generation: 0,
            layout: Cell::new(LayoutRegions::default()),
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
            composer,
            input_history: InputHistory::default(),
            completion_visibility: CompletionVisibility::Visible,
            chat_scroll_offset: 0,
            unread_below: 0,
            jingle_offer: None,
            extdisco: Vec::new(),
            voice_state: VoiceState::Idle,
            audio_status: None,
            camera_status: CameraDeviceStatus::Idle,
            audio_levels: AudioLevelSnapshot::default(),
            dominant_speaker: None,
            video_enabled: true,
            pinned_video_source: None,
            video_frames: HashMap::new(),
            local_video_frame: None,
            next_video_frame_seq: 0,
            preferred_input: None,
            preferred_output: None,
            preferred_camera: None,
            banner: None,
            spinner_frame: 0,
        }
    }

    /// Returns `true` only while a connecting or video-waiting spinner needs periodic ticks.
    #[must_use]
    pub(crate) fn needs_tick(&self) -> bool {
        matches!(self.connection, ConnectionState::Connecting)
            || matches!(self.voice_state, VoiceState::Connecting)
            || self
                .active_video_source()
                .is_some_and(|src| self.active_video_frame(&src).is_none())
    }

    /// Returns `true` when the in-room chat composer currently owns keyboard focus.
    #[must_use]
    pub(crate) const fn is_composer_focused(&self) -> bool {
        matches!(self.screen, Screen::Room)
            && matches!(self.room_focus, RoomFocus::Chat)
            && matches!(self.overlay, Overlay::None)
    }

    /// Returns the localized placeholder text for the in-room chat composer.
    #[must_use]
    pub(crate) fn composer_placeholder() -> String {
        rust_i18n::t!("room.chat_placeholder").into_owned()
    }

    /// Updates the composer cursor visibility to reflect whether the composer is focused.
    pub(crate) fn sync_composer_focus(&mut self) {
        let focused = self.is_composer_focused();
        kerm_tui::set_composer_cursor(&mut self.composer, &self.theme, focused);
    }

    /// Applies a theme preset while preserving `NO_COLOR`.
    pub(crate) fn set_theme(&mut self, preset: ThemePreset) {
        self.theme_preset = preset;
        self.theme = Theme::resolve(preset, self.theme.monochrome);
        let placeholder = Self::composer_placeholder();
        let focused = self.is_composer_focused();
        kerm_tui::configure_composer_textarea(
            &mut self.composer,
            &self.theme,
            &placeholder,
            focused,
        );
    }

    /// Opens the interactive `/theme` live-preview picker modal.
    pub(crate) fn open_theme_picker(&mut self) {
        self.overlay = Overlay::ThemePicker(ThemePickerState::open(self.theme_preset));
        self.sync_composer_focus();
    }

    /// Returns the composer's current text joined with newlines.
    #[must_use]
    pub(crate) fn composer_text(&self) -> String {
        self.composer.lines().join("\n")
    }

    /// Replaces the composer with a fresh empty [`TextArea`].
    pub(crate) fn clear_composer(&mut self) {
        let placeholder = Self::composer_placeholder();
        self.composer =
            kerm_tui::new_composer_textarea(&self.theme, &placeholder, self.is_composer_focused());
        self.completion_visibility = CompletionVisibility::Visible;
    }

    /// Replaces the composer contents and moves the cursor to the end of the text.
    #[cfg(test)]
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        let placeholder = Self::composer_placeholder();
        let style = ComposerStyle {
            theme: &self.theme,
            placeholder: &placeholder,
            focused: self.is_composer_focused(),
        };
        kerm_tui::replace_composer_text(&mut self.composer, style, text, false);
    }

    /// Returns active slash-command completion candidates for the current composer buffer.
    #[must_use]
    pub(crate) fn slash_completions(&self) -> Vec<SlashCompletion> {
        let input = self.composer_text();
        crate::command::complete_slash(&input)
    }

    /// Scrolls the chat stream upward by `lines`, clamped to the recorded `chat_max_scroll`.
    pub(crate) fn scroll_chat_up(&mut self, lines: u16) {
        self.chat_scroll_offset = self.chat_scroll_offset.saturating_add(lines);
        self.clamp_chat_scroll(self.layout.get().chat_max_scroll);
    }

    /// Scrolls the chat stream downward by `lines`, clamping to `chat_max_scroll` first.
    pub(crate) fn scroll_chat_down(&mut self, lines: u16) {
        let max_scroll = self.layout.get().chat_max_scroll;
        self.chat_scroll_offset = self
            .chat_scroll_offset
            .min(max_scroll)
            .saturating_sub(lines);
        self.clamp_chat_scroll(max_scroll);
    }

    /// Resets the chat scroll position to the newest messages and clears `unread_below`.
    pub(crate) const fn scroll_chat_to_bottom(&mut self) {
        self.chat_scroll_offset = 0;
        self.unread_below = 0;
    }

    /// Clamps `chat_scroll_offset` to `max_scroll` and clears `unread_below` when at the bottom.
    pub(crate) fn clamp_chat_scroll(&mut self, max_scroll: u16) {
        self.chat_scroll_offset = self.chat_scroll_offset.min(max_scroll);
        if self.chat_scroll_offset == 0 {
            self.unread_below = 0;
        }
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

    /// Returns `true` when `sid` matches the currently active Jingle offer.
    #[must_use]
    pub(crate) fn is_active_jingle_sid(&self, sid: &str) -> bool {
        self.jingle_offer
            .as_ref()
            .is_some_and(|offer| offer.sid == sid)
    }

    /// Updates local audio mute state and zeroes the local level meter when muted.
    pub(crate) const fn apply_local_audio_muted(&mut self, muted: bool) {
        self.local_media.audio_muted = muted;
        if muted {
            self.audio_levels.local_level = 0.0;
        }
    }

    /// Clears transient voice/media state (levels, speaker, video frames, and camera status).
    pub(crate) fn clear_voice_media_state(&mut self) {
        self.audio_levels = AudioLevelSnapshot::default();
        self.dominant_speaker = None;
        self.video_frames.clear();
        self.local_video_frame = None;
        self.camera_status = CameraDeviceStatus::Idle;
    }

    /// Resets room-scoped state and bumps session and voice generations to fence stale async events.
    pub(crate) fn reset_room(&mut self) {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.voice_generation = self.voice_generation.wrapping_add(1);
        self.screen = Screen::Lobby;
        self.overlay = Overlay::None;
        self.room_focus = RoomFocus::Controls;
        self.active_room = None;
        self.connection = ConnectionState::Disconnected;
        self.local_media = MediaFlags::default();
        self.participants.clear();
        self.messages.clear();
        self.clear_composer();
        self.input_history.reset_navigation();
        self.scroll_chat_to_bottom();
        self.jingle_offer = None;
        self.extdisco.clear();
        self.voice_state = VoiceState::Idle;
        self.audio_status = None;
        self.video_enabled = true;
        self.pinned_video_source = None;
        self.clear_voice_media_state();
    }

    /// Resets room-scoped state and transitions into `room`, returning the new session generation.
    pub(crate) fn begin_room_join(&mut self, room: String) -> u64 {
        self.reset_room();
        self.screen = Screen::Room;
        self.active_room = Some(room);
        self.banner = None;
        self.session_generation
    }
}
