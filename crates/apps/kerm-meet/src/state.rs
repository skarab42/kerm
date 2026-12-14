//! Pure TEA application state, composer helpers, and video stage resolution for `kerm-meet`.

mod chat;
mod media;
mod overlays;
mod transcript;
mod video;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    time::Instant,
};

use kerm_core::UpdateCheckFrequency;
use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, CameraDeviceStatus, VoiceState};
use kerm_meet_rt::{ConnectionState, ExtDiscoService, MediaFlags, Participant, RoomMessage};
use kerm_tui::{
    BannerKind, CompletionVisibility, ComposerStyle, GraphicsProtocol, InputHistory, KeymapFile,
    NotifyCapabilities, SlashCompletion, Theme, ThemePreset, ThemeRegistry,
};
use ratatui_textarea::TextArea;

pub(crate) use self::{
    overlays::{
        AudioPickerSection, AudioPickerState, CameraPickerState, LaunchContext, LayoutRegions,
        Overlay,
    },
    transcript::{ChatTranscriptCache, TranscriptViewRequest},
    video::{SequencedFrame, VideoStageSource},
};
use crate::{config::MeetNotificationConfig, keymap::MeetKeymap};

/// Notification category used for independent per-kind rate limiting in `kerm-meet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MeetNotifyKind {
    /// Incoming room chat message from a remote participant.
    Chat,
    /// New remote participant joined the room.
    ParticipantJoined,
}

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
    pub(crate) theme_registry: ThemeRegistry,
    pub(crate) theme_name: String,
    pub(crate) theme: Theme,
    pub(crate) keymap: MeetKeymap,
    pub(crate) keymap_file: KeymapFile,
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
    pub(crate) participants_scroll: usize,
    pub(crate) messages: VecDeque<RoomMessage>,
    pub(crate) messages_revision: u64,
    pub(crate) first_message_seq: u64,
    pub(crate) transcript_cache: RefCell<ChatTranscriptCache>,
    pub(crate) pending_outgoing_chat: Option<String>,
    pub(crate) composer: TextArea<'static>,
    pub(crate) input_history: InputHistory,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) chat_scroll_offset: u16,
    pub(crate) unread_below: usize,
    pub(crate) active_jingle_sid: Option<String>,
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

    // Notifications & terminal focus tracking
    pub(crate) notify_caps: NotifyCapabilities,
    pub(crate) terminal_focused: bool,
    pub(crate) notifications: MeetNotificationConfig,
    pub(crate) unread_unfocused_chat: usize,
    pub(crate) last_window_title: Option<String>,
    pub(crate) room_joined_at: Option<Instant>,
    pub(crate) last_notify_at: HashMap<MeetNotifyKind, Instant>,

    // Transient toast banner & spinner
    pub(crate) banner: Option<String>,
    pub(crate) banner_kind: BannerKind,
    pub(crate) spinner_frame: usize,
    pub(crate) update_check: UpdateCheckFrequency,
    pub(crate) available_update_version: Option<String>,
    pub(crate) launch: LaunchContext,
}

impl AppState {
    /// Creates an initial Lobby state seeded from persisted config.
    #[expect(
        clippy::too_many_lines,
        reason = "single struct literal initializing all AppState fields"
    )]
    #[must_use]
    pub(crate) fn new(preset: ThemePreset, nick: String, recent_rooms: Vec<String>) -> Self {
        let theme = Theme::resolve(preset, Theme::env_no_color());
        Self {
            screen: Screen::Lobby,
            overlay: Overlay::None,
            theme_registry: ThemeRegistry::builtin(),
            theme_name: preset.as_str().to_owned(),
            graphics_protocol: GraphicsProtocol::detect(theme.monochrome),
            composer: Self::new_composer(&theme, false),
            theme,
            keymap: MeetKeymap::default(),
            keymap_file: KeymapFile::default(),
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
            participants_scroll: 0,
            messages: VecDeque::new(),
            messages_revision: 0,
            first_message_seq: 0,
            transcript_cache: RefCell::new(ChatTranscriptCache::default()),
            pending_outgoing_chat: None,
            input_history: InputHistory::default(),
            completion_visibility: CompletionVisibility::Visible,
            chat_scroll_offset: 0,
            unread_below: 0,
            active_jingle_sid: None,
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
            notify_caps: NotifyCapabilities::detect_from_env(|_| None),
            terminal_focused: true,
            notifications: MeetNotificationConfig::default(),
            unread_unfocused_chat: 0,
            last_window_title: None,
            room_joined_at: None,
            last_notify_at: HashMap::new(),
            banner: None,
            banner_kind: BannerKind::Error,
            spinner_frame: 0,
            update_check: UpdateCheckFrequency::default(),
            available_update_version: None,
            launch: LaunchContext::default(),
        }
    }

    /// Returns `true` only while a connecting, video-waiting, or update spinner needs periodic ticks.
    #[must_use]
    pub(crate) fn needs_tick(&self) -> bool {
        let update_busy = matches!(&self.overlay, Overlay::Update(u) if u.is_busy());
        self.launch.resolving_code
            || matches!(self.connection, ConnectionState::Connecting)
            || matches!(self.voice_state, VoiceState::Connecting)
            || self
                .active_video_source()
                .is_some_and(|src| self.active_video_frame(&src).is_none())
            || update_busy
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

    /// Returns the composer's current text joined with newlines.
    #[must_use]
    pub(crate) fn composer_text(&self) -> String {
        self.composer.lines().join("\n")
    }

    /// Replaces the composer with a fresh empty [`TextArea`].
    pub(crate) fn clear_composer(&mut self) {
        self.composer = Self::new_composer(&self.theme, self.is_composer_focused());
        self.completion_visibility = CompletionVisibility::Visible;
    }

    fn new_composer(theme: &Theme, focused: bool) -> TextArea<'static> {
        let placeholder = Self::composer_placeholder();
        kerm_tui::new_composer_textarea(ComposerStyle::new(theme, &placeholder, focused))
    }

    /// Replaces the composer contents and moves the cursor to the end of the text.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        let placeholder = Self::composer_placeholder();
        let style = ComposerStyle::new(&self.theme, &placeholder, self.is_composer_focused());
        kerm_tui::replace_composer_text(&mut self.composer, style, text, false);
    }

    /// Returns active slash-command completion candidates for the current composer buffer.
    #[must_use]
    pub(crate) fn slash_completions(&self) -> Vec<SlashCompletion> {
        let input = self.composer_text();
        crate::command::complete_slash(&input, &self.theme_registry)
    }

    /// Returns `true` when `sid` matches the currently active Jingle session.
    #[must_use]
    pub(crate) fn is_active_jingle_sid(&self, sid: &str) -> bool {
        self.active_jingle_sid.as_deref() == Some(sid)
    }

    /// Resets room-scoped state and bumps session and voice generations to fence stale async events.
    pub(crate) fn reset_room(&mut self) {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.voice_generation = self.voice_generation.wrapping_add(1);
        self.screen = Screen::Lobby;
        self.overlay = Overlay::None;
        self.keymap.reset_pending();
        self.room_focus = RoomFocus::Controls;
        self.active_room = None;
        self.launch.room_subject = None;
        self.launch.resolving_code = false;
        self.launch.code_resolve_generation = self.launch.code_resolve_generation.wrapping_add(1);
        self.connection = ConnectionState::Disconnected;
        self.local_media = MediaFlags::default();
        self.participants.clear();
        self.participants_scroll = 0;
        self.clear_messages();
        self.pending_outgoing_chat = None;
        self.clear_composer();
        self.input_history.reset_navigation();
        self.scroll_chat_to_bottom();
        self.active_jingle_sid = None;
        self.extdisco.clear();
        self.voice_state = VoiceState::Idle;
        self.audio_status = None;
        self.video_enabled = true;
        self.pinned_video_source = None;
        self.room_joined_at = None;
        self.unread_unfocused_chat = 0;
        self.last_notify_at.clear();
        self.clear_voice_media_state();
    }

    /// Sets an informational toast banner (`•`).
    pub(crate) fn set_info_banner(&mut self, message: String) {
        self.banner = Some(message);
        self.banner_kind = BannerKind::Info;
    }

    /// Sets an error toast banner (`!`).
    pub(crate) fn set_error_banner(&mut self, message: String) {
        self.banner = Some(message);
        self.banner_kind = BannerKind::Error;
    }

    /// Clears any active toast banner and resets its severity to [`BannerKind::Error`].
    pub(crate) fn clear_banner(&mut self) {
        self.banner = None;
        self.banner_kind = BannerKind::Error;
    }

    /// Resets room-scoped state and transitions into `room`, returning the new session generation.
    pub(crate) fn begin_room_join(&mut self, room: String) -> u64 {
        self.reset_room();
        self.screen = Screen::Room;
        self.active_room = Some(room);
        self.launch.room_subject = self.launch.initial_subject.take();
        self.clear_banner();
        self.session_generation
    }
}
