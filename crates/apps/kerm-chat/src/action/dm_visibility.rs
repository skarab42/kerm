//! Hide/close and auto-unhide transitions for 1-on-1 DMs and Group Messages (GMs).

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::sidebar::build_conversation_visibility_pref;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    DmAction, Effect, QueryEffect, composer_submit::ComposerTarget, mute::channel_display_label,
    params::SetConversationVisibilityParams, workspace::fallback_from_removed_channel,
};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Executes `/close` on the active channel (or thread's parent channel).
pub(super) fn cmd_close(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    close_conversation_by_id(state, target.channel_id(state), true)
}

/// Hides/closes the currently highlighted sidebar DM or GM row (`x` or Actions menu).
pub(super) fn close_selected_sidebar_conversation(state: &mut AppState) -> Vec<Effect> {
    close_conversation_by_id(state, state.selected_channel_id(), false)
}

/// Optimistically hides `channel_id` from the sidebar and persists `direct_channel_show = "false"`
/// or `group_channel_show = "false"`.
///
/// Public and private channels are rejected: when `report_invalid_kind` is `true` (`/close`),
/// a localized error banner is displayed; otherwise (sidebar shortcut `x`), it is a silent no-op.
pub(super) fn close_conversation_by_id(
    state: &mut AppState,
    channel_id: Option<Uuid>,
    report_invalid_kind: bool,
) -> Vec<Effect> {
    let Some(channel) =
        channel_id.and_then(|id| state.channels.iter().find(|ch| ch.id == id).cloned())
    else {
        if report_invalid_kind {
            state.set_error(t!("cmd.close_only_dm_gm").into_owned());
        }
        return Vec::new();
    };
    let channel_id = channel.id;
    if !matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
        if report_invalid_kind {
            state.set_error(t!("cmd.close_only_dm_gm").into_owned());
        }
        return Vec::new();
    }
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let me_id = me.id;
    let Some(preference) = build_conversation_visibility_pref(&channel, me_id, false) else {
        return Vec::new();
    };

    let label = channel_display_label(state, channel_id);
    state
        .hidden_conversations
        .set_channel_hidden(&channel, Some(me_id), true);
    state.rebuild_sidebar();

    let mut effects = fallback_from_removed_channel(state, channel_id);
    effects.push(Effect::Query(QueryEffect::SetConversationVisibility(
        SetConversationVisibilityParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            preference,
            visible: false,
            label: Some(label),
        },
    )));
    effects
}

/// If `channel_id` is a hidden DM or GM, optimistically unhides it, rebuilds the sidebar, and
/// emits a silent `SetConversationVisibility` (`visible: true`) persistence effect.
pub(super) fn auto_unhide_conversation(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let Some(me_id) = state.me.as_ref().map(|m| m.id) else {
        return Vec::new();
    };
    let Some(channel) = state
        .channels
        .iter()
        .find(|ch| ch.id == channel_id)
        .cloned()
    else {
        return Vec::new();
    };
    if !state
        .hidden_conversations
        .is_channel_hidden(&channel, Some(me_id))
    {
        return Vec::new();
    }
    state
        .hidden_conversations
        .set_channel_hidden(&channel, Some(me_id), false);
    state.rebuild_sidebar();

    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let Some(preference) = build_conversation_visibility_pref(&channel, me_id, true) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::SetConversationVisibility(
        SetConversationVisibilityParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            preference,
            visible: true,
            label: None,
        },
    ))]
}

/// Reduces DM/GM visibility persistence outcomes.
pub(super) fn reduce_dm_visibility(state: &mut AppState, action: DmAction) -> Vec<Effect> {
    match action {
        DmAction::ConversationVisibilityUpdated {
            generation,
            visible,
            label,
        } => apply_conversation_visibility_updated(state, generation, visible, label.as_deref()),
        DmAction::ConversationVisibilityFailed {
            generation,
            channel_id,
            visible,
            message,
        } => apply_conversation_visibility_failed(state, generation, channel_id, visible, message),
        _ => Vec::new(),
    }
}

fn apply_conversation_visibility_updated(
    state: &mut AppState,
    generation: u64,
    visible: bool,
    label: Option<&str>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if !visible {
        let safe_name = sanitize_terminal_text(label.unwrap_or(""));
        state.set_info(t!("dm.closed_notice", name = safe_name.as_str()).into_owned());
    }
    Vec::new()
}

fn apply_conversation_visibility_failed(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    visible: bool,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if !visible {
        let me_id = state.me.as_ref().map(|m| m.id);
        if let Some(channel) = state
            .channels
            .iter()
            .find(|ch| ch.id == channel_id)
            .cloned()
            && state
                .hidden_conversations
                .set_channel_hidden(&channel, me_id, false)
        {
            state.rebuild_sidebar();
        }
    }
    state.set_error(message);
    Vec::new()
}
