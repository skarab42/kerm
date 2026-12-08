//! Pure TEA application state, overlays, composer, and mouse layout regions for `kerm-meet`.

use std::cell::Cell;

use kerm_meet_media::{AudioDeviceStatus, AudioDevices, AudioLevelSnapshot, VoiceState};
use kerm_meet_rt::{
    ConnectionState, ExtDiscoService, JingleOffer, MediaFlags, Participant, RoomMessage,
};
use kerm_tui::{
    CompletionVisibility, InputHistory, SlashCompletion, Theme, ThemePickerState, ThemePreset,
};
use ratatui::layout::Rect;
use ratatui_textarea::{CursorMove, TextArea};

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

/// Active list inside the `/audio` device picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioPickerSection {
    /// Microphone / capture devices list.
    Input,
    /// Speaker / headphone playback devices list.
    Output,
}

/// Interactive state for the `/audio` device picker modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioPickerState {
    pub(crate) devices: AudioDevices,
    pub(crate) section: AudioPickerSection,
    pub(crate) input_selected: usize,
    pub(crate) output_selected: usize,
}

impl AudioPickerState {
    /// Opens the picker pre-selecting the currently preferred (or default) input/output devices.
    #[must_use]
    pub(crate) fn open(
        devices: AudioDevices,
        current_input: Option<&str>,
        current_output: Option<&str>,
    ) -> Self {
        let input_selected = find_device_idx(&devices.inputs, current_input);
        let output_selected = find_device_idx(&devices.outputs, current_output);
        Self {
            devices,
            section: AudioPickerSection::Input,
            input_selected,
            output_selected,
        }
    }

    /// Returns the selected `(input, output)` device names.
    #[must_use]
    pub(crate) fn selected_names(&self) -> (Option<String>, Option<String>) {
        let input = self
            .devices
            .inputs
            .get(self.input_selected)
            .map(|d| d.name.clone());
        let output = self
            .devices
            .outputs
            .get(self.output_selected)
            .map(|d| d.name.clone());
        (input, output)
    }
}

fn find_device_idx(list: &[kerm_meet_media::AudioDeviceInfo], preferred: Option<&str>) -> usize {
    if let Some(name) = preferred
        && let Some(idx) = list.iter().position(|d| d.name == name)
    {
        return idx;
    }
    list.iter().position(|d| d.is_default).unwrap_or(0)
}

/// Active centered modal overlay (identical pattern to `kerm-chat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// No modal overlay open.
    None,
    /// Centered scrollable `/help` / `/?` modal.
    Help { scroll: u16 },
    /// Interactive `/theme` live-preview modal (reverts to `original` on `Esc`).
    ThemePicker(ThemePickerState),
    /// Interactive `/audio` input/output device picker modal.
    AudioPicker(AudioPickerState),
}

/// Recorded screen regions updated during `ui::draw` for mouse hit-testing and VT100 tail-clearing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LayoutRegions {
    pub(crate) sidebar: Rect,
    pub(crate) chat_area: Rect,
    pub(crate) chat_max_scroll: u16,
    pub(crate) composer: Rect,
    pub(crate) overlay_modal: Rect,
    pub(crate) help_max_scroll: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) theme_list: Rect,
    pub(crate) lobby_recent: Rect,
    pub(crate) lobby_recent_offset: usize,
}

/// Complete renderable state of `kerm-meet`.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) screen: Screen,
    pub(crate) overlay: Overlay,
    pub(crate) theme_preset: ThemePreset,
    pub(crate) no_color: bool,
    pub(crate) theme: Theme,
    pub(crate) should_quit: bool,
    pub(crate) session_generation: u64,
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
    pub(crate) audio_levels: AudioLevelSnapshot,
    pub(crate) preferred_input: Option<String>,
    pub(crate) preferred_output: Option<String>,

    // Transient error toast & spinner
    pub(crate) banner: Option<String>,
    pub(crate) spinner_frame: usize,
}

impl AppState {
    /// Creates an initial Lobby state seeded from persisted config.
    #[must_use]
    pub(crate) fn new(preset: ThemePreset, nick: String, recent_rooms: Vec<String>) -> Self {
        let no_color = Theme::env_no_color();
        let theme = Theme::resolve(preset, no_color);
        let composer = fresh_composer(&theme);
        Self {
            screen: Screen::Lobby,
            overlay: Overlay::None,
            theme_preset: preset,
            no_color,
            theme,
            should_quit: false,
            session_generation: 0,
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
            audio_levels: AudioLevelSnapshot::default(),
            preferred_input: None,
            preferred_output: None,
            banner: None,
            spinner_frame: 0,
        }
    }

    /// Returns `true` only while a connecting spinner needs periodic ticks (zero idle wakeups).
    #[must_use]
    pub(crate) const fn needs_tick(&self) -> bool {
        matches!(self.connection, ConnectionState::Connecting)
            || matches!(self.voice_state, VoiceState::Connecting)
    }

    /// Applies a theme preset while preserving `NO_COLOR`.
    pub(crate) fn set_theme(&mut self, preset: ThemePreset) {
        self.theme_preset = preset;
        self.theme = Theme::resolve(preset, self.no_color);
        self.composer
            .set_placeholder_style(ratatui::style::Style::default().fg(self.theme.text_muted));
    }

    /// Opens the interactive `/theme` live-preview picker modal.
    pub(crate) fn open_theme_picker(&mut self) {
        self.overlay = Overlay::ThemePicker(ThemePickerState::open(self.theme_preset));
    }

    /// Returns the composer's current text joined with newlines.
    #[must_use]
    pub(crate) fn composer_text(&self) -> String {
        self.composer.lines().join("\n")
    }

    /// Replaces the composer with a fresh empty [`TextArea`].
    pub(crate) fn clear_composer(&mut self) {
        self.composer = fresh_composer(&self.theme);
        self.completion_visibility = CompletionVisibility::Visible;
    }

    /// Replaces the composer contents and moves the cursor to the end of the text.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        self.composer = fresh_composer(&self.theme);
        self.composer.insert_str(text);
    }

    /// Replaces the composer contents and places the cursor on the first row (for `↑` history).
    pub(crate) fn replace_composer_text_at_start(&mut self, text: &str) {
        self.composer = fresh_composer(&self.theme);
        self.composer.insert_str(text);
        self.composer.move_cursor(CursorMove::Top);
        self.composer.move_cursor(CursorMove::End);
    }

    /// Returns active slash-command completion candidates for the current composer buffer.
    #[must_use]
    pub(crate) fn slash_completions(&self) -> Vec<SlashCompletion> {
        let input = self.composer_text();
        crate::command::complete_slash(&input)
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

    /// Resets room-scoped state and bumps `session_generation` to fence stale async events.
    pub(crate) fn reset_room(&mut self) {
        self.session_generation = self.session_generation.wrapping_add(1);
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
        self.chat_scroll_offset = 0;
        self.unread_below = 0;
        self.jingle_offer = None;
        self.extdisco.clear();
        self.voice_state = VoiceState::Idle;
        self.audio_status = None;
        self.audio_levels = AudioLevelSnapshot::default();
    }
}

fn fresh_composer(theme: &Theme) -> TextArea<'static> {
    let mut ta = TextArea::default();
    ta.set_cursor_line_style(ratatui::style::Style::default());
    ta.set_placeholder_text(rust_i18n::t!("room.chat_placeholder").into_owned());
    ta.set_placeholder_style(ratatui::style::Style::default().fg(theme.text_muted));
    ta
}
