//! Notification filtering, per-channel cooldowns, mention matching, and tab-title badge sync.

use std::time::Instant;

use crossterm::event::KeyEvent;
use kerm_chat_api::{
    ChannelNotifyProps,
    models::{
        channel::{ChannelMember, ChannelType},
        post::Post,
    },
};
use kerm_chat_core::{
    config::NotifyMode,
    markdown::strip_markdown_to_plain_text,
    notify::{
        IncomingPostNotifyContext, NotifyChannelArg, parse_notify_channel_arg,
        resolve_thread_follow_state, should_notify_incoming_post,
        should_notify_persistent_notification,
    },
};
use kerm_tui::{NotifySettingsOutcome, sanitize_terminal_text};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::state::{AppState, MainView, NotifySettingsState, Overlay};

/// Default terminal window/tab title when unread count is zero or title badges are disabled.
pub(crate) const BASE_WINDOW_TITLE: &str = "kerm-chat";

/// Computes total unread count across non-muted channels, mentions in muted channels,
/// and unread followed threads.
#[must_use]
pub(crate) fn total_unread_badge_count(state: &AppState) -> u64 {
    kerm_chat_core::notify::total_unread_badge_count(
        &state.channel_entries,
        state.threads_view.inbox.unread_threads_count,
        state.threads_view.inbox.unread_threads_mentions,
    )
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
    let mut last_notify_at = std::mem::take(&mut state.last_notify_at);
    let should_notify = build_incoming_post_notify_context(state, post)
        .is_some_and(|ctx| should_notify_incoming_post(&ctx, post, &mut last_notify_at, now));
    state.last_notify_at = last_notify_at;
    if !should_notify {
        return None;
    }
    let title = format_notification_title(state, post.channel_id);
    Some(build_post_notification_effect(state, post, title))
}

/// Evaluates whether a `persistent_notification_triggered` event should trigger an urgent
/// notification/bell (bypassing mentions-only mode, channel mute, and cooldown).
pub(crate) fn maybe_notify_persistent_notification(
    state: &AppState,
    post: &Post,
) -> Option<Effect> {
    let ctx = build_incoming_post_notify_context(state, post)?;
    if !should_notify_persistent_notification(&ctx, post) {
        return None;
    }
    let base_title = format_notification_title(state, post.channel_id);
    let title = t!("notify.urgent_title", title = base_title.as_str()).into_owned();
    Some(build_post_notification_effect(state, post, title))
}

fn build_incoming_post_notify_context<'a>(
    state: &'a AppState,
    post: &Post,
) -> Option<IncomingPostNotifyContext<'a>> {
    let me = state.me.as_ref()?;
    let channel_kind = state
        .channels
        .iter()
        .find(|ch| ch.id == post.channel_id)
        .map(|ch| ch.kind);
    let channel_notify = state.members.get(&post.channel_id).map_or_else(
        ChannelNotifyProps::default,
        ChannelMember::parsed_notify_props,
    );
    let (viewed_channel_id, viewed_thread_id) = resolve_viewed_targets(state);
    let locally_authored_root = post
        .root_id
        .is_some_and(|root_id| is_locally_authored_root(state, root_id, me.id));
    let thread_follow = resolve_thread_follow_state(
        &state.threads_view.inbox,
        post.root_id,
        channel_notify.channel_auto_follow_threads,
        locally_authored_root,
    );
    Some(IncomingPostNotifyContext {
        config: state.notifications,
        client_focused: state.terminal_focused,
        viewed_channel_id,
        viewed_thread_id,
        me_id: me.id,
        me_username: &me.username,
        me_status: state.statuses.get(&me.id),
        channel_kind,
        channel_muted: is_channel_muted(state, post.channel_id),
        channel_notify,
        thread_follow,
    })
}

fn build_post_notification_effect(state: &AppState, post: &Post, title: String) -> Effect {
    let cfg = state.notifications;
    let body = format_notification_body(state, post, cfg.preview);
    Effect::Session(SessionEffect::Notify {
        title,
        body,
        desktop: cfg.desktop,
        bell: cfg.bell,
    })
}

/// Executes `/notify [off|mentions|all|test|channel [target]]`.
pub(super) fn cmd_notify(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let Some(raw) = arg else {
        state.open_overlay(Overlay::NotifySettings(NotifySettingsState::open(
            crate::ui::notify_mode_index(state.notifications.mode),
        )));
        return Vec::new();
    };
    let trimmed = raw.trim();
    if let Some(ch_arg) = parse_notify_channel_arg(trimmed) {
        let target = match ch_arg {
            NotifyChannelArg::Active => None,
            NotifyChannelArg::Target(t) => Some(t),
        };
        return super::channel_notify::cmd_notify_channel(state, target);
    }
    if trimmed.eq_ignore_ascii_case("test") {
        state.set_info(t!("notify.test_sent").into_owned());
        return vec![build_test_notification_effect(state)];
    }
    let Some(mode) = NotifyMode::parse_arg(trimmed) else {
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
    let Overlay::NotifySettings(modal) = &mut state.overlay else {
        return Vec::new();
    };
    match kerm_tui::handle_notify_settings_key(&mut state.keymap.common, modal, key) {
        NotifySettingsOutcome::Close => {
            state.dismiss_overlay();
            Vec::new()
        }
        NotifySettingsOutcome::Activate(idx) => activate_notify_settings_item(state, idx),
        NotifySettingsOutcome::Test => {
            state.set_info(t!("notify.test_sent").into_owned());
            vec![build_test_notification_effect(state)]
        }
        NotifySettingsOutcome::Move | NotifySettingsOutcome::Ignored => Vec::new(),
    }
}

/// Moves the selection highlight inside [`Overlay::NotifySettings`].
pub(super) fn move_notify_settings(state: &mut AppState, delta: isize) {
    if let Overlay::NotifySettings(modal) = &mut state.overlay {
        modal.move_by(delta);
    }
}

/// Applies the radio selection or checkbox toggle at `idx` and persists immediately.
pub(super) fn activate_notify_settings_item(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let cfg = &mut state.notifications;
    if !kerm_tui::apply_notify_settings_item(
        idx,
        [NotifyMode::Off, NotifyMode::Mentions, NotifyMode::All],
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

fn resolve_viewed_targets(state: &AppState) -> (Option<uuid::Uuid>, Option<uuid::Uuid>) {
    let viewed_channel_id = (state.main_view == MainView::Channel)
        .then_some(state.active_channel_id)
        .flatten();
    let viewed_thread_id = matches!(state.main_view, MainView::Channel | MainView::Threads)
        .then(|| state.thread.as_deref().map(|t| t.session.root_post_id))
        .flatten();
    (viewed_channel_id, viewed_thread_id)
}

fn is_locally_authored_root(state: &AppState, root_id: uuid::Uuid, me_id: uuid::Uuid) -> bool {
    state
        .stream
        .buffer
        .posts
        .iter()
        .any(|p| p.id == root_id && p.user_id == me_id)
        || state
            .thread
            .as_deref()
            .and_then(|t| t.session.root_post(&t.stream.buffer))
            .is_some_and(|root| root.id == root_id && root.user_id == me_id)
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
    let plain = strip_markdown_to_plain_text(&post.message);
    let text = sanitize_terminal_text(&plain);
    let snippet = if !text.trim().is_empty() {
        text.trim().to_owned()
    } else if let Some(summary) = post.attachment_summary() {
        let plain_summary = strip_markdown_to_plain_text(&summary);
        sanitize_terminal_text(&plain_summary).trim().to_owned()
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
