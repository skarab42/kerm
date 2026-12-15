//! Responsive keycap help bar for the `kerm-meet` room footer.

use kerm_tui::{CommonComposerAction, CommonGlobalAction, build_responsive_help_bar};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use rust_i18n::t;

use crate::{
    keymap::{MeetControlsAction, MeetKeymap},
    state::{AppState, RoomFocus},
};

pub(in crate::ui) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let km = &state.keymap;
    let resolved = match state.room_focus {
        RoomFocus::Controls => controls_help_entries(km, state.launch.from_chat),
        RoomFocus::Chat => chat_help_entries(km, state.launch.from_chat),
    };
    let drop_keys = drop_priority_keys(km);
    let drop_refs: Vec<&str> = drop_keys.iter().map(String::as_str).collect();
    let bindings: Vec<(&str, &str)> = resolved
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let line = build_responsive_help_bar(&bindings, area.width, &drop_refs, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn push_key(items: &mut Vec<(String, String)>, key: Option<String>, i18n_key: &str) {
    if let Some(key) = key {
        items.push((key, t!(i18n_key).into_owned()));
    }
}

const fn quit_help_i18n_key(from_chat: bool) -> &'static str {
    if from_chat {
        "room.help_back_to_chat"
    } else {
        "room.help_quit"
    }
}

fn controls_help_entries(km: &MeetKeymap, from_chat: bool) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleMic),
        "room.help_mic",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleCamera),
        "room.help_cam",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleHand),
        "room.help_hand",
    );
    push_key(
        &mut items,
        km.controls
            .primary_key(MeetControlsAction::ToggleVideoStage),
        "room.help_video",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::OpenAudioPicker),
        "room.help_audio",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        "room.help_chat",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::LeaveRoom),
        "room.help_leave",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::OpenHelp),
        "room.help_help",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Quit),
        quit_help_i18n_key(from_chat),
    );
    items
}

fn chat_help_entries(km: &MeetKeymap, from_chat: bool) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.composer.primary_key(CommonComposerAction::Send),
        "room.help_send",
    );
    push_key(
        &mut items,
        km.composer.primary_key(CommonComposerAction::Newline),
        "room.help_newline",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        "room.help_controls",
    );
    items.push(("/?".to_owned(), t!("room.help_help").into_owned()));
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Quit),
        quit_help_i18n_key(from_chat),
    );
    items
}

fn drop_priority_keys(km: &MeetKeymap) -> Vec<String> {
    [
        km.controls.primary_key(MeetControlsAction::OpenAudioPicker),
        km.controls
            .primary_key(MeetControlsAction::ToggleVideoStage),
        km.controls.primary_key(MeetControlsAction::ToggleHand),
        km.composer.primary_key(CommonComposerAction::Newline),
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        km.controls.primary_key(MeetControlsAction::LeaveRoom),
    ]
    .into_iter()
    .flatten()
    .collect()
}
