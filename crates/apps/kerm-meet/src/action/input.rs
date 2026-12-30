//! Top-level keyboard dispatch and room controls routing driven by [`crate::keymap::MeetKeymap`].

use kerm_meet_media::{AudioDeviceStatus, VoiceCommand};
use kerm_meet_rt::MeetCommand;
use kerm_tui::{
    ChordEventExt, CommonComposerAction, CommonGlobalAction, CommonNavAction, ComposerContext,
    ComposerStyle, DispatchOutcome, LayerMatch, event::KeyEvent, is_bare_printable_char,
};
use rust_i18n::t;

use super::{Effect, composer, leave_room, lobby, overlays, video};
use crate::{
    keymap::{MeetControlsAction, MeetGlobalAction},
    state::{AppState, Overlay, RoomFocus, Screen},
};

pub(super) fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let common_outcome = state
        .keymap
        .common
        .chord
        .dispatch_key_layers_with(key, false, |seq| state.keymap.common.global.probe(seq));
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::Quit) => {
            state.should_quit = true;
            return vec![Effect::DisconnectSession];
        }
        DispatchOutcome::Matched(CommonGlobalAction::Redraw) => {
            return vec![Effect::Redraw];
        }
        DispatchOutcome::Aborted => return Vec::new(),
        _ => {}
    }

    if state.overlay != Overlay::None {
        return overlays::handle_overlay_key(state, key, &common_outcome);
    }

    match state.screen {
        Screen::Lobby => handle_lobby_dispatch(state, key, &common_outcome),
        Screen::Room => handle_room_dispatch(state, key, &common_outcome),
    }
}

fn dispatch_meet_global(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    match state
        .keymap
        .common
        .chord
        .dispatch_key_layers_with(key, false, |seq| state.keymap.global.probe(seq))
    {
        DispatchOutcome::Matched(MeetGlobalAction::OpenThemePicker) => {
            state.open_theme_picker();
            Some(Vec::new())
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Some(Vec::new()),
        DispatchOutcome::Unmatched => None,
    }
}

fn handle_lobby_dispatch(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            state.keymap.reset_pending();
            state.clear_banner();
            Vec::new()
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            state.keymap.reset_pending();
            lobby::cycle_lobby_field(state, false);
            Vec::new()
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            state.keymap.reset_pending();
            lobby::cycle_lobby_field(state, true);
            Vec::new()
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Vec::new(),
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {
            dispatch_meet_global(state, key).unwrap_or_else(|| lobby::handle_lobby_key(state, key))
        }
    }
}

fn handle_room_dispatch(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            handle_room_focus_cycle(state, false)
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            handle_room_focus_cycle(state, true)
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            state.keymap.reset_pending();
            match state.room_focus {
                RoomFocus::Controls => state.clear_banner(),
                RoomFocus::Chat => composer::handle_composer_esc(state),
            }
            Vec::new()
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Vec::new(),
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {
            dispatch_meet_global(state, key)
                .unwrap_or_else(|| dispatch_active_room_pane(state, key))
        }
    }
}

fn handle_room_focus_cycle(state: &mut AppState, reverse: bool) -> Vec<Effect> {
    if state.room_focus == RoomFocus::Chat {
        let completions = state.slash_completions();
        let placeholder = AppState::composer_placeholder();
        let focused = state.is_composer_focused();
        let mut ctx = ComposerContext {
            textarea: &mut state.composer,
            history: &mut state.input_history,
            visibility: &mut state.completion_visibility,
            style: ComposerStyle::new(&state.theme, &placeholder, focused),
        };
        if kerm_tui::handle_composer_tab_key(&mut ctx, &completions, reverse) {
            return Vec::new();
        }
    }
    state.keymap.reset_pending();
    state.room_focus = match state.room_focus {
        RoomFocus::Controls => RoomFocus::Chat,
        RoomFocus::Chat => RoomFocus::Controls,
    };
    state.sync_composer_focus();
    Vec::new()
}

fn dispatch_active_room_pane(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.room_focus {
        RoomFocus::Controls => handle_room_controls_key(state, key),
        RoomFocus::Chat => handle_room_chat_pane_key(state, key),
    }
}

fn handle_room_chat_pane_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    enum RoomChatKey {
        Nav(CommonNavAction),
        Composer(CommonComposerAction),
    }

    let allow_nav = state.keymap.common.chord.is_pending() || !is_bare_printable_char(key);
    match state.keymap.common.chord.dispatch_key_layers(key, |seq| {
        let nav = if allow_nav {
            state
                .keymap
                .common
                .nav
                .probe_filtered(seq, |a| {
                    matches!(a, CommonNavAction::PageUp | CommonNavAction::PageDown)
                })
                .map(RoomChatKey::Nav)
        } else {
            LayerMatch::None
        };
        nav.or_else(|| state.keymap.composer.probe(seq).map(RoomChatKey::Composer))
    }) {
        DispatchOutcome::Matched(RoomChatKey::Nav(CommonNavAction::PageUp)) => {
            state.scroll_chat_up(5);
            Vec::new()
        }
        DispatchOutcome::Matched(RoomChatKey::Nav(CommonNavAction::PageDown)) => {
            state.scroll_chat_down(5);
            Vec::new()
        }
        DispatchOutcome::Matched(RoomChatKey::Composer(action)) => {
            composer::apply_room_composer_action(state, action, key)
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Vec::new(),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {
            composer::apply_composer_edit(state, key)
        }
    }
}

fn handle_room_controls_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let DispatchOutcome::Matched(action) = state
        .keymap
        .common
        .chord
        .dispatch_key(&state.keymap.controls, key)
    else {
        return Vec::new();
    };
    match action {
        MeetControlsAction::ToggleMic => toggle_local_mic(state),
        MeetControlsAction::ToggleCamera => {
            video::set_local_camera_muted(state, !state.local_media.video_muted)
        }
        MeetControlsAction::ToggleHand => {
            state.local_media.raised_hand = !state.local_media.raised_hand;
            vec![Effect::SendMeetCommand(MeetCommand::SetRaisedHand(
                state.local_media.raised_hand,
            ))]
        }
        MeetControlsAction::ToggleVideoStage => {
            video::set_video_enabled(state, !state.video_enabled)
        }
        MeetControlsAction::NextSpeaker => video::cycle_pinned_speaker(state, true),
        MeetControlsAction::PrevSpeaker => video::cycle_pinned_speaker(state, false),
        MeetControlsAction::OpenAudioPicker => vec![Effect::LoadAudioDevices {
            generation: state.session_generation,
        }],
        MeetControlsAction::OpenCameraPicker => vec![Effect::LoadCameraDevices {
            generation: state.session_generation,
        }],
        MeetControlsAction::LeaveRoom => leave_room(state),
        MeetControlsAction::OpenHelp => {
            state.keymap.reset_pending();
            state.overlay = Overlay::Help { scroll: 0 };
            state.sync_composer_focus();
            Vec::new()
        }
        nav => apply_controls_nav(state, nav),
    }
}

fn apply_controls_nav(state: &mut AppState, action: MeetControlsAction) -> Vec<Effect> {
    let half_page = (state.layout.get().chat_area.height / 2).max(3);
    match action {
        MeetControlsAction::MoveUp => state.scroll_participants_up(1),
        MeetControlsAction::MoveDown => state.scroll_participants_down(1),
        MeetControlsAction::PageUp => state.scroll_chat_up(5),
        MeetControlsAction::PageDown => state.scroll_chat_down(5),
        MeetControlsAction::HalfPageUp => state.scroll_chat_up(half_page),
        MeetControlsAction::HalfPageDown => state.scroll_chat_down(half_page),
        MeetControlsAction::JumpTop => state.scroll_chat_to_top(),
        MeetControlsAction::JumpBottom => state.scroll_chat_to_bottom(),
        _ => {}
    }
    Vec::new()
}

fn toggle_local_mic(state: &mut AppState) -> Vec<Effect> {
    if state.local_media.audio_muted {
        match state.audio_status {
            Some(AudioDeviceStatus::ListenOnly { .. }) => {
                state.set_error_banner(t!("error.no_mic").into_owned());
                return Vec::new();
            }
            Some(AudioDeviceStatus::Unavailable { .. }) => {
                let audio_key = state
                    .keymap
                    .controls
                    .primary_key(MeetControlsAction::OpenAudioPicker);
                state.set_error_banner(super::events::format_audio_lost_banner(
                    audio_key.as_deref(),
                ));
                return Vec::new();
            }
            Some(AudioDeviceStatus::Ready { .. }) | None => {}
        }
    }
    let muted = !state.local_media.audio_muted;
    state.apply_local_audio_muted(muted);
    vec![
        Effect::SendMeetCommand(MeetCommand::SetAudioMuted(muted)),
        Effect::SendVoiceCommand(VoiceCommand::SetMuted(muted)),
    ]
}
