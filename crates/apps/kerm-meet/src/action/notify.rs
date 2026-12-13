//! Notification filtering, cooldowns, room-join grace window, `OSC 0` tab title sync,
//! and `/notify` command & modal handlers for `kerm-meet`.

use std::time::{Duration, Instant};

use crossterm::event::KeyEvent;
use kerm_meet_rt::{Participant, RoomMessage};
use kerm_tui::{
    NotifySettingsOutcome, NotifySettingsState, sanitize_terminal_text, truncate_to_width,
};
use rust_i18n::t;

use super::Effect;
use crate::{
    config::MeetNotifyMode,
    state::{AppState, MeetNotifyKind, Overlay},
};

/// Minimum interval between notifications of the same [`MeetNotifyKind`].
pub(crate) const NOTIFY_COOLDOWN: Duration = Duration::from_secs(3);

/// Grace period after joining a room during which initial participant Roster presence is suppressed.
pub(crate) const ROOM_JOIN_GRACE_WINDOW: Duration = Duration::from_secs(3);

/// Base terminal window/tab title for `kerm-meet`.
pub(crate) const BASE_WINDOW_TITLE: &str = "kerm-meet";

/// Maximum display width for room chat preview bodies inside notifications.
const MAX_PREVIEW_BODY_WIDTH: usize = 160;

/// Updates terminal focus state, clearing unfocused unread counts and syncing `OSC 0` on gain.
pub(super) fn handle_focus_changed(state: &mut AppState, focused: bool) -> Vec<Effect> {
    state.terminal_focused = focused;
    if focused {
        state.unread_unfocused_chat = 0;
        sync_window_title(state).into_iter().collect()
    } else {
        Vec::new()
    }
}

/// Recovers terminal focus on user input (`Key`/`Mouse`/`Paste`), syncing `OSC 0` if regained.
pub(super) fn with_focus_recovery(
    state: &mut AppState,
    run: impl FnOnce(&mut AppState) -> Vec<Effect>,
) -> Vec<Effect> {
    let regained = !state.terminal_focused;
    state.terminal_focused = true;
    if regained {
        state.unread_unfocused_chat = 0;
    }
    let mut effects = run(state);
    if regained
        && !state.should_quit
        && let Some(title_effect) = sync_window_title(state)
    {
        effects.push(title_effect);
    }
    effects
}

/// Emits [`Effect::SetWindowTitle`] only when the computed window title has changed.
///
/// Independent of [`MeetNotifyMode`]: active whenever `notifications.title_badge` is `true`.
/// When toggled from `true` to `false`, emits an empty title once to reset `OSC 0`.
pub(crate) fn sync_window_title(state: &mut AppState) -> Option<Effect> {
    if !state.notifications.title_badge {
        return state
            .last_window_title
            .take()
            .map(|_| Effect::SetWindowTitle(String::new()));
    }
    let desired = compute_window_title(state);
    if state.last_window_title.as_deref() == Some(desired.as_str()) {
        return None;
    }
    state.last_window_title = Some(desired.clone());
    Some(Effect::SetWindowTitle(desired))
}

fn compute_window_title(state: &AppState) -> String {
    let Some(room) = state.active_room.as_deref() else {
        return BASE_WINDOW_TITLE.to_owned();
    };
    let clean_room = sanitize_terminal_text(room);
    if state.unread_unfocused_chat > 0 {
        format!(
            "({}) {BASE_WINDOW_TITLE} · {clean_room}",
            state.unread_unfocused_chat
        )
    } else {
        format!("{BASE_WINDOW_TITLE} · {clean_room}")
    }
}

/// Evaluates unfocused-unread title sync and optional alert for an incoming room chat message.
pub(crate) fn maybe_notify_chat_message(
    state: &mut AppState,
    msg: &RoomMessage,
    now: Instant,
) -> Vec<Effect> {
    if msg.is_self || state.terminal_focused {
        return Vec::new();
    }
    state.unread_unfocused_chat = state.unread_unfocused_chat.saturating_add(1);
    let mut effects = Vec::new();
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    let cfg = state.notifications;
    if cfg.mode == MeetNotifyMode::Off || (!cfg.desktop && !cfg.bell) {
        return effects;
    }
    if is_throttled(state, MeetNotifyKind::Chat, now) {
        return effects;
    }
    state.last_notify_at.insert(MeetNotifyKind::Chat, now);
    let title = room_notification_title(state);
    let body = format_chat_notification_body(msg, cfg.preview);
    effects.push(Effect::Notify {
        title,
        body,
        desktop: cfg.desktop,
        bell: cfg.bell,
    });
    effects
}

/// Evaluates whether a newly joined remote participant should emit a notification.
pub(crate) fn maybe_notify_participant_joined(
    state: &mut AppState,
    participant: &Participant,
    existed: bool,
    now: Instant,
) -> Option<Effect> {
    let cfg = state.notifications;
    if existed
        || participant.is_self
        || state.terminal_focused
        || cfg.mode != MeetNotifyMode::All
        || (!cfg.desktop && !cfg.bell)
    {
        return None;
    }
    let joined_at = state.room_joined_at?;
    if now.saturating_duration_since(joined_at) < ROOM_JOIN_GRACE_WINDOW {
        return None;
    }
    if is_throttled(state, MeetNotifyKind::ParticipantJoined, now) {
        return None;
    }
    state
        .last_notify_at
        .insert(MeetNotifyKind::ParticipantJoined, now);
    let title = room_notification_title(state);
    let body = if cfg.preview {
        let nick = sanitize_terminal_text(&participant.nick);
        t!("notify.participant_joined", nick = nick).into_owned()
    } else {
        t!("notify.participant_joined_generic").into_owned()
    };
    Some(Effect::Notify {
        title,
        body,
        desktop: cfg.desktop,
        bell: cfg.bell,
    })
}

fn is_throttled(state: &AppState, kind: MeetNotifyKind, now: Instant) -> bool {
    state
        .last_notify_at
        .get(&kind)
        .is_some_and(|prev| now.saturating_duration_since(*prev) < NOTIFY_COOLDOWN)
}

fn room_notification_title(state: &AppState) -> String {
    state
        .active_room
        .as_deref()
        .map(sanitize_terminal_text)
        .filter(|room| !room.is_empty())
        .unwrap_or_else(|| BASE_WINDOW_TITLE.to_owned())
}

fn format_chat_notification_body(msg: &RoomMessage, show_preview: bool) -> String {
    if !show_preview {
        return t!("notify.new_message").into_owned();
    }
    let body = sanitize_terminal_text(&msg.body);
    let snippet = truncate_to_width(body.trim(), MAX_PREVIEW_BODY_WIDTH);
    let sender = sanitize_terminal_text(&msg.sender_nick);
    if snippet.is_empty() {
        t!("notify.new_message").into_owned()
    } else if sender.is_empty() {
        snippet
    } else {
        format!("{sender}: {snippet}")
    }
}

/// Executes `/notify [off|chat|all|test]`.
pub(super) fn cmd_notify(state: &mut AppState, arg: &str) -> Vec<Effect> {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        state.overlay = Overlay::NotifySettings(NotifySettingsState::open(
            state.notifications.mode.as_index(),
        ));
        state.sync_composer_focus();
        return Vec::new();
    }
    if trimmed.eq_ignore_ascii_case("test") {
        state.set_info_banner(t!("notify.test_sent").into_owned());
        return vec![build_test_notification_effect(state)];
    }
    let Some(mode) = MeetNotifyMode::parse_arg(trimmed) else {
        state.set_error_banner(t!("notify.usage").into_owned());
        return Vec::new();
    };
    state.notifications.mode = mode;
    let label = match mode {
        MeetNotifyMode::Off => t!("notify.mode_off"),
        MeetNotifyMode::Chat => t!("notify.mode_chat"),
        MeetNotifyMode::All => t!("notify.mode_all"),
    };
    state.set_info_banner(t!("notify.mode_updated", mode = label.as_ref()).into_owned());
    persist_and_sync_title(state)
}

/// Handles keyboard input while [`Overlay::NotifySettings`] is open.
pub(super) fn handle_notify_settings_key(
    state: &mut AppState,
    mut modal: NotifySettingsState,
    key: KeyEvent,
) -> Vec<Effect> {
    match kerm_tui::handle_notify_settings_key(&mut state.keymap.common, &mut modal, key) {
        NotifySettingsOutcome::Close => Vec::new(),
        NotifySettingsOutcome::Activate(idx) => {
            state.overlay = Overlay::NotifySettings(modal);
            activate_notify_settings_item(state, idx)
        }
        NotifySettingsOutcome::Test => {
            state.overlay = Overlay::NotifySettings(modal);
            state.set_info_banner(t!("notify.test_sent").into_owned());
            vec![build_test_notification_effect(state)]
        }
        NotifySettingsOutcome::Move | NotifySettingsOutcome::Ignored => {
            state.overlay = Overlay::NotifySettings(modal);
            Vec::new()
        }
    }
}

/// Applies the radio selection or checkbox toggle at `idx` (`0..7`) and persists immediately.
pub(super) fn activate_notify_settings_item(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let cfg = &mut state.notifications;
    if !kerm_tui::apply_notify_settings_item(
        idx,
        [
            MeetNotifyMode::Off,
            MeetNotifyMode::Chat,
            MeetNotifyMode::All,
        ],
        &mut cfg.mode,
        [
            &mut cfg.desktop,
            &mut cfg.bell,
            &mut cfg.title_badge,
            &mut cfg.preview,
        ],
    ) {
        return Vec::new();
    }
    persist_and_sync_title(state)
}

fn persist_and_sync_title(state: &mut AppState) -> Vec<Effect> {
    let mut effects = vec![Effect::SaveNotifications(state.notifications)];
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

/// Builds a test notification effect using current `desktop`/`bell` flags
/// (falling back to `desktop: true` when both are off so the backend is always exercised).
#[must_use]
pub(crate) fn build_test_notification_effect(state: &AppState) -> Effect {
    let cfg = state.notifications;
    let desktop = cfg.desktop || !cfg.bell;
    Effect::Notify {
        title: t!("notify.test_title").into_owned(),
        body: t!("notify.test_body").into_owned(),
        desktop,
        bell: cfg.bell,
    }
}
