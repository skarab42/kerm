//! Notification filtering, per-channel cooldowns, mention matching, and tab-title badge sync.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::models::{
    channel::{ChannelMember, ChannelType},
    post::Post,
    user::PresenceState,
};
use kerm_tui::{sanitize_terminal_text, wrap_index};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::{
    config::NotifyMode,
    state::{AppState, NotifySettingsState, Overlay, effective_mention_count},
};

/// Minimum interval between notifications for the same channel to prevent alert storms.
pub(crate) const CHANNEL_NOTIFY_COOLDOWN: Duration = Duration::from_secs(3);

/// Default terminal window/tab title when unread count is zero or title badges are disabled.
pub(crate) const BASE_WINDOW_TITLE: &str = "kerm-chat";

/// Computes total unread count across non-muted channels plus mentions in muted channels.
#[must_use]
pub(crate) fn total_unread_badge_count(state: &AppState) -> u64 {
    state
        .channel_entries
        .iter()
        .map(|entry| {
            let mentions = effective_mention_count(&entry.unread);
            if entry.muted {
                mentions
            } else if entry.unread.unread_root_count > 0 {
                entry.unread.unread_root_count.max(mentions)
            } else if entry.unread.has_unread {
                entry.unread.unread_count.max(mentions).max(1)
            } else {
                mentions
            }
        })
        .sum()
}

/// Clears any previously emitted window title (e.g. when toggling badges off or leaving chat).
pub(crate) fn clear_window_title(state: &mut AppState) -> Option<Effect> {
    state
        .last_window_title
        .take()
        .map(|_| Effect::Session(SessionEffect::SetWindowTitle(String::new())))
}

/// Emits [`SessionEffect::SetWindowTitle`] only when the computed window title has changed.
pub(crate) fn sync_window_title(state: &mut AppState) -> Option<Effect> {
    if !state.notifications.title_badge {
        return clear_window_title(state);
    }
    let unread = total_unread_badge_count(state);
    let desired = if unread > 0 {
        format!("({unread}) {BASE_WINDOW_TITLE}")
    } else {
        BASE_WINDOW_TITLE.to_owned()
    };
    if state.last_window_title.as_deref() == Some(desired.as_str()) {
        return None;
    }
    state.last_window_title = Some(desired.clone());
    Some(Effect::Session(SessionEffect::SetWindowTitle(desired)))
}

/// Evaluates whether an incoming realtime `posted` event should trigger a notification/bell.
pub(crate) fn maybe_notify_incoming_post(
    state: &mut AppState,
    post: &Post,
    now: Instant,
) -> Option<Effect> {
    let cfg = state.notifications;
    if cfg.mode == NotifyMode::Off || (!cfg.desktop && !cfg.bell) || state.terminal_focused {
        return None;
    }
    let me = state.me.as_ref()?;
    if post.user_id == me.id || state.statuses.get(&me.id) == Some(&PresenceState::Dnd) {
        return None;
    }
    if is_channel_muted(state, post.channel_id) {
        return None;
    }
    if cfg.mode == NotifyMode::Mentions && !matches_mentions_mode(state, post, &me.username) {
        return None;
    }
    if state
        .last_notify_at
        .get(&post.channel_id)
        .is_some_and(|prev| now.saturating_duration_since(*prev) < CHANNEL_NOTIFY_COOLDOWN)
    {
        return None;
    }
    state.last_notify_at.insert(post.channel_id, now);
    let title = format_notification_title(state, post.channel_id);
    let body = format_notification_body(state, post, cfg.preview);
    Some(Effect::Session(SessionEffect::Notify {
        title,
        body,
        desktop: cfg.desktop,
        bell: cfg.bell,
    }))
}

/// Executes `/notify [off|mentions|all|test]`.
pub(super) fn cmd_notify(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let Some(raw) = arg else {
        state.open_overlay(Overlay::NotifySettings(NotifySettingsState::open(
            state.notifications.mode,
        )));
        return Vec::new();
    };
    if raw.trim().eq_ignore_ascii_case("test") {
        state.set_info(t!("notify.test_sent").into_owned());
        return vec![build_test_notification_effect(state)];
    }
    let Some(mode) = NotifyMode::parse_arg(raw) else {
        state.set_error(t!("notify.usage").into_owned());
        return Vec::new();
    };
    state.notifications.mode = mode;
    let label = match mode {
        NotifyMode::Off => t!("notify.mode_off"),
        NotifyMode::Mentions => t!("notify.mode_mentions"),
        NotifyMode::All => t!("notify.mode_all"),
    };
    state.set_info(t!("notify.mode_updated", mode = label.as_ref()).into_owned());
    let mut effects = vec![Effect::Session(SessionEffect::SaveNotifications(
        state.notifications,
    ))];
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

/// Handles keyboard input while [`Overlay::NotifySettings`] is open.
pub(super) fn handle_notify_settings_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.dismiss_overlay();
            Vec::new()
        }
        KeyCode::Up | KeyCode::Char('k') => {
            move_notify_settings(state, -1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            move_notify_settings(state, 1);
            Vec::new()
        }
        KeyCode::Char(' ') | KeyCode::Enter => {
            let Overlay::NotifySettings(modal) = state.overlay else {
                return Vec::new();
            };
            activate_notify_settings_item(state, modal.selected)
        }
        KeyCode::Char('t' | 'T') => {
            state.set_info(t!("notify.test_sent").into_owned());
            vec![build_test_notification_effect(state)]
        }
        _ => Vec::new(),
    }
}

/// Moves the selection highlight inside [`Overlay::NotifySettings`].
pub(super) fn move_notify_settings(state: &mut AppState, delta: isize) {
    if let Overlay::NotifySettings(modal) = &mut state.overlay {
        modal.selected = wrap_index(modal.selected, delta, NotifySettingsState::ITEM_COUNT)
            .unwrap_or(modal.selected);
    }
}

/// Applies the radio selection or checkbox toggle at `idx` and persists immediately.
pub(super) fn activate_notify_settings_item(state: &mut AppState, idx: usize) -> Vec<Effect> {
    match idx {
        0 => state.notifications.mode = NotifyMode::Off,
        1 => state.notifications.mode = NotifyMode::Mentions,
        2 => state.notifications.mode = NotifyMode::All,
        3 => state.notifications.desktop = !state.notifications.desktop,
        4 => state.notifications.bell = !state.notifications.bell,
        5 => state.notifications.title_badge = !state.notifications.title_badge,
        6 => state.notifications.preview = !state.notifications.preview,
        _ => return Vec::new(),
    }
    let mut effects = vec![Effect::Session(SessionEffect::SaveNotifications(
        state.notifications,
    ))];
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

/// Builds a test notification effect using the user's current `desktop`/`bell` flags
/// (falling back to `desktop: true` when both are off so the test always exercises the backend).
#[must_use]
pub(crate) fn build_test_notification_effect(state: &AppState) -> Effect {
    let cfg = state.notifications;
    let desktop = cfg.desktop || !cfg.bell;
    Effect::Session(SessionEffect::Notify {
        title: t!("notify.test_title").into_owned(),
        body: t!("notify.test_body").into_owned(),
        desktop,
        bell: cfg.bell,
    })
}

fn is_channel_muted(state: &AppState, channel_id: uuid::Uuid) -> bool {
    state
        .members
        .get(&channel_id)
        .is_some_and(ChannelMember::is_muted)
        || state
            .channel_entries
            .iter()
            .find(|entry| entry.channel.id == channel_id)
            .is_some_and(|entry| entry.muted)
}

fn matches_mentions_mode(state: &AppState, post: &Post, my_username: &str) -> bool {
    let is_dm = state
        .channels
        .iter()
        .find(|ch| ch.id == post.channel_id)
        .is_some_and(|ch| matches!(ch.kind, ChannelType::Direct | ChannelType::Group));
    is_dm || post_mentions_user(&post.message, my_username)
}

/// Returns `true` when `message` mentions `@username`, `@all`, `@here`, or `@channel` on word
/// boundaries (case-insensitive).
#[must_use]
pub(crate) fn post_mentions_user(message: &str, username: &str) -> bool {
    let triggers = [username, "all", "here", "channel"];
    for (at_idx, _) in message.match_indices('@') {
        let preceded_by_word = message[..at_idx]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
        if preceded_by_word {
            continue;
        }
        let after = &message[at_idx + 1..];
        if triggers
            .iter()
            .any(|trigger| !trigger.is_empty() && starts_with_mention_token(after, trigger))
        {
            return true;
        }
    }
    false
}

fn starts_with_mention_token(after_at: &str, trigger: &str) -> bool {
    let mut after_chars = after_at.chars();
    for expected in trigger.chars() {
        let Some(actual) = after_chars.next() else {
            return false;
        };
        if !actual.eq_ignore_ascii_case(&expected)
            && actual.to_lowercase().to_string() != expected.to_lowercase().to_string()
        {
            return false;
        }
    }
    match after_chars.next() {
        None => true,
        Some('.') => !after_chars.next().is_some_and(char::is_alphanumeric),
        Some(next) => !(next.is_alphanumeric() || matches!(next, '_' | '-')),
    }
}

fn format_notification_title(state: &AppState, channel_id: uuid::Uuid) -> String {
    let Some(entry) = state
        .channel_entries
        .iter()
        .find(|entry| entry.channel.id == channel_id)
    else {
        return BASE_WINDOW_TITLE.to_owned();
    };
    let clean = sanitize_terminal_text(&entry.label);
    match entry.channel.kind {
        ChannelType::Public | ChannelType::Private => {
            if clean.starts_with('#') {
                clean
            } else {
                format!("#{clean}")
            }
        }
        ChannelType::Direct | ChannelType::Group => clean,
    }
}

fn format_notification_body(state: &AppState, post: &Post, show_preview: bool) -> String {
    if !show_preview {
        return t!("notify.new_message").into_owned();
    }
    let text = sanitize_terminal_text(&post.message);
    let snippet = if !text.trim().is_empty() {
        text.trim().to_owned()
    } else if let Some(summary) = post.attachment_summary() {
        sanitize_terminal_text(&summary).trim().to_owned()
    } else {
        t!("notify.new_message").into_owned()
    };
    state
        .users
        .get(&post.user_id)
        .map(|user| sanitize_terminal_text(user.display_label()))
        .filter(|author| !author.is_empty())
        .map_or_else(|| snippet.clone(), |author| format!("{author}: {snippet}"))
}
