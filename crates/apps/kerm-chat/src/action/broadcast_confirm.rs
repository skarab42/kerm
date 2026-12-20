//! Large-channel broadcast mention (`@all`/`@channel`/`@here`) interception and confirmation.

use crossterm::event::KeyEvent;
use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::{
    BroadcastMention, channel_requires_broadcast_confirm, detect_broadcast_mentions,
};
use kerm_tui::{CommonNavAction, DispatchOutcome};
use uuid::Uuid;

use super::{
    Effect, QueryEffect,
    composer_submit::{ComposerTarget, execute_plain_message_send},
};
use crate::state::{
    AppState, BroadcastConfirmState, BroadcastSendTarget, Overlay, PendingBroadcastSend,
};

/// Checks whether a plain message submission in `target` must be intercepted for large-channel
/// broadcast confirmation (`@all`, `@channel`, `@here`).
///
/// Returns `Some(effects)` when intercepted (modal opened, on-demand stats fetch emitted, or
/// duplicate submission suppressed while a check is already in flight). Returns `None` when the
/// caller should proceed directly with sending.
pub(super) fn maybe_intercept_broadcast_send(
    state: &mut AppState,
    target: ComposerTarget,
    raw_trimmed: &str,
    message: &str,
) -> Option<Vec<Effect>> {
    let send_target = to_send_target(state, target)?;
    let channel_id = send_target.channel_id();
    let channel = state.channels.iter().find(|ch| ch.id == channel_id)?;
    if !matches!(channel.kind, ChannelType::Public | ChannelType::Private) {
        return None;
    }
    let mentions = detect_broadcast_mentions(message);
    if mentions.is_empty() {
        return None;
    }
    if state.pending_broadcast_check.is_some() {
        return Some(Vec::new());
    }
    let channel_kind = channel.kind;
    let channel_name = channel_display_label(channel);

    if let Some(&member_count) = state.channel_member_counts.get(&channel_id) {
        if channel_requires_broadcast_confirm(channel_kind, member_count) {
            open_broadcast_confirm(
                state,
                BroadcastConfirmState {
                    target: send_target,
                    channel_name,
                    channel_kind,
                    member_count,
                    raw_trimmed: raw_trimmed.to_owned(),
                    message: message.to_owned(),
                    mentions,
                },
            );
            return Some(Vec::new());
        }
        return None;
    }

    let subdomain = state.active_server()?.name.clone();
    let request_id = state.next_broadcast_check_request_id();
    state.pending_broadcast_check = Some(PendingBroadcastSend {
        request_id,
        target: send_target,
        raw_trimmed: raw_trimmed.to_owned(),
        message: message.to_owned(),
        mentions,
    });
    Some(vec![Effect::Query(QueryEffect::LoadChannelStats {
        generation: state.workspace_generation,
        subdomain,
        channel_id,
        broadcast_check_request_id: Some(request_id),
    })])
}

/// Applies a completed `GET /api/v4/channels/:id/stats` response, updating the workspace cache
/// and resolving any matching in-flight broadcast confirmation check.
pub(super) fn apply_channel_stats_loaded(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    broadcast_check_request_id: Option<u64>,
    member_count: Option<u64>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if let Some(count) = member_count {
        state.channel_member_counts.insert(channel_id, count);
    }
    let Some(req_id) = broadcast_check_request_id else {
        return Vec::new();
    };
    let Some(pending) = state
        .pending_broadcast_check
        .take_if(|p| p.request_id == req_id)
    else {
        return Vec::new();
    };
    if !composer_still_matches(state, pending.target, &pending.raw_trimmed) {
        return Vec::new();
    }
    let Some(channel) = state.channels.iter().find(|ch| ch.id == channel_id) else {
        return Vec::new();
    };
    let (channel_kind, channel_name) = (channel.kind, channel_display_label(channel));
    if let Some(count) = member_count
        && channel_requires_broadcast_confirm(channel_kind, count)
    {
        open_broadcast_confirm(
            state,
            BroadcastConfirmState {
                target: pending.target,
                channel_name,
                channel_kind,
                member_count: count,
                raw_trimmed: pending.raw_trimmed,
                message: pending.message,
                mentions: pending.mentions,
            },
        );
        return Vec::new();
    }
    execute_plain_message_send(
        state,
        from_send_target(pending.target),
        &pending.raw_trimmed,
        pending.message,
    )
}

/// Handles keyboard input while `Overlay::BroadcastConfirm` is open.
pub(super) fn handle_broadcast_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => confirm_broadcast_send(state),
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {
            Vec::new()
        }
    }
}

/// Confirms the active `Overlay::BroadcastConfirm` modal and executes the normal send path.
pub(super) fn confirm_broadcast_send(state: &mut AppState) -> Vec<Effect> {
    let Overlay::BroadcastConfirm(confirm) = state.take_overlay() else {
        return Vec::new();
    };
    if !target_is_still_active(state, confirm.target) {
        return Vec::new();
    }
    let composer_target = from_send_target(confirm.target);
    execute_plain_message_send(
        state,
        composer_target,
        &confirm.raw_trimmed,
        confirm.message,
    )
}

fn open_broadcast_confirm(state: &mut AppState, confirm: BroadcastConfirmState) {
    state.open_overlay(Overlay::BroadcastConfirm(Box::new(confirm)));
}

fn to_send_target(state: &AppState, target: ComposerTarget) -> Option<BroadcastSendTarget> {
    match target {
        ComposerTarget::Channel => Some(BroadcastSendTarget::Channel {
            channel_id: state.active_channel_id?,
        }),
        ComposerTarget::Thread {
            channel_id,
            root_post_id,
        } => Some(BroadcastSendTarget::Thread {
            channel_id,
            root_post_id,
        }),
    }
}

const fn from_send_target(target: BroadcastSendTarget) -> ComposerTarget {
    match target {
        BroadcastSendTarget::Channel { .. } => ComposerTarget::Channel,
        BroadcastSendTarget::Thread {
            channel_id,
            root_post_id,
        } => ComposerTarget::Thread {
            channel_id,
            root_post_id,
        },
    }
}

fn target_is_still_active(state: &AppState, target: BroadcastSendTarget) -> bool {
    match target {
        BroadcastSendTarget::Channel { channel_id } => state.active_channel_id == Some(channel_id),
        BroadcastSendTarget::Thread {
            channel_id,
            root_post_id,
        } => state.thread.as_deref().is_some_and(|t| {
            t.session.channel_id == channel_id && t.session.root_post_id == root_post_id
        }),
    }
}

fn composer_still_matches(state: &AppState, target: BroadcastSendTarget, expected: &str) -> bool {
    if !target_is_still_active(state, target) {
        return false;
    }
    let current = match target {
        BroadcastSendTarget::Channel { .. } => state.composer.lines().join("\n"),
        BroadcastSendTarget::Thread { .. } => state
            .thread
            .as_deref()
            .map_or_default(|t| t.composer.lines().join("\n")),
    };
    current.trim() == expected
}

fn channel_display_label(channel: &kerm_chat_api::models::channel::Channel) -> String {
    let label = if channel.display_name.trim().is_empty() {
        &channel.name
    } else {
        &channel.display_name
    };
    crate::format::sanitize_terminal_text(label)
}

/// Formats detected broadcast mentions as a comma-separated handle string (e.g. `"@channel, @here"`).
#[must_use]
pub(crate) fn format_broadcast_mentions(mentions: &[BroadcastMention]) -> String {
    mentions
        .iter()
        .map(|m| m.as_handle())
        .collect::<Vec<_>>()
        .join(", ")
}
