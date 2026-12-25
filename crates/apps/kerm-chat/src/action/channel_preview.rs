//! Public Channel Preview Mode transitions, read-only mutation guards, channel join flow,
//! and channel lifecycle async result reduction.

use kerm_chat_api::{PostPageCursor, models::channel::Channel};
use kerm_chat_core::channel_lifecycle::channel_display_name;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, QueryEffect, SessionEffect, drafts::flush_active_drafts,
    mention_search::cancel_mention_search_effect, params::PostLoadParams,
    workspace::open_channel_by_id,
};
use crate::{
    format::sanitize_terminal_text,
    keymap::ChatMessagesAction,
    state::{AppState, FocusPane, LoadStatus, MainView, Overlay},
};

/// Channel browse, Quick Switcher public channel discovery, and join result actions.
#[derive(Debug)]
pub(crate) enum ChannelLifecycleAction {
    BrowseLoaded {
        generation: u64,
        search_gen: u64,
        channels: Vec<Channel>,
    },
    BrowseFailed {
        generation: u64,
        search_gen: u64,
        message: String,
    },
    SwitcherChannelsLoaded {
        generation: u64,
        search_gen: u64,
        channels: Vec<Channel>,
    },
    SwitcherChannelsFailed {
        generation: u64,
        search_gen: u64,
    },
    Joined {
        generation: u64,
        channel: Box<Channel>,
        open_after_join: bool,
    },
    /// `(generation, channel_id, localized_error_message)`.
    JoinFailed(u64, Uuid, String),
}

/// Returns `true` when `action` mutates server state and must be blocked in Public Channel
/// Preview Mode (shared by main message stream and thread stream).
pub(super) const fn is_preview_blocked_message_action(action: ChatMessagesAction) -> bool {
    matches!(
        action,
        ChatMessagesAction::Edit
            | ChatMessagesAction::Delete
            | ChatMessagesAction::React
            | ChatMessagesAction::PinPost
            | ChatMessagesAction::Remind
            | ChatMessagesAction::MarkUnread
            | ChatMessagesAction::Bookmark
    )
}

/// Enters read-only Public Channel Preview Mode for an unjoined public `channel`.
///
/// Loads the channel's latest posts without sending a read receipt (`MarkChannelViewed`),
/// saving drafts, or subscribing to typing presence (`WatchChannel`).
pub(super) fn enter_channel_preview(state: &mut AppState, channel: Channel) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let mut effects = flush_active_drafts(state);
    effects.extend(cancel_mention_search_effect(state));

    if state.preview_channel.is_none()
        && let Some(prev_id) = state.active_channel_id
        && state.has_channel_entry(prev_id)
    {
        state.preview_return_channel_id = Some(prev_id);
    }

    let channel_id = channel.id;
    state.preview_channel = Some(channel);
    state.active_channel_id = Some(channel_id);
    state.main_view = MainView::Channel;
    state.focus = FocusPane::Composer;
    state.reset_active_channel_state();
    state.clear_composer();
    state.suppress_channel_read_receipt = true;
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
    state.sync_composer_placeholder();
    state.sync_composer_focus();

    let request_id = state.next_posts_request_id();
    effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
        PostLoadParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            cursor: PostPageCursor::Latest,
            request_id,
            reset_scroll: true,
        },
    )));
    effects
}

/// Exits Public Channel Preview Mode and returns to `preview_return_channel_id` if still joined.
pub(super) fn exit_channel_preview(state: &mut AppState) -> Vec<Effect> {
    if state.preview_channel.is_none() {
        return Vec::new();
    }
    state.preview_channel = None;
    state.joining_channel_id = None;
    let return_id = state
        .preview_return_channel_id
        .take()
        .filter(|&id| state.has_channel_entry(id))
        .or_else(|| state.channel_entries.first().map(|e| e.channel.id));

    if let Some(channel_id) = return_id {
        open_channel_by_id(state, channel_id)
    } else {
        state.active_channel_id = None;
        state.reset_active_channel_state();
        state.sync_composer_placeholder();
        state.sync_composer_focus();
        Vec::new()
    }
}

/// Dispatches `SessionEffect::JoinChannel` for `channel` unless a join is already in flight.
pub(super) fn trigger_join_channel(
    state: &mut AppState,
    channel: Channel,
    open_after_join: bool,
) -> Vec<Effect> {
    if state.joining_channel_id == Some(channel.id) {
        return Vec::new();
    }
    let (subdomain, user_id) = match (state.active_server(), state.me.as_ref()) {
        (Some(server), Some(me)) => (server.name.clone(), me.id),
        _ => return Vec::new(),
    };
    state.joining_channel_id = Some(channel.id);
    vec![Effect::Session(SessionEffect::JoinChannel {
        generation: state.workspace_generation,
        subdomain,
        channel: Box::new(channel),
        user_id,
        open_after_join,
    })]
}

/// Triggers joining the currently previewed public channel (used by `Enter` / click on banner).
pub(super) fn join_previewed_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(channel) = state.preview_channel.clone() else {
        return Vec::new();
    };
    trigger_join_channel(state, channel, true)
}

/// Guards mutating actions while in Public Channel Preview Mode.
///
/// Returns `true` (and sets a localized read-only info banner) when the action must be blocked.
pub(super) fn guard_preview_mutation(state: &mut AppState) -> bool {
    if !state.is_previewing_channel() {
        return false;
    }
    state.set_info(t!("preview.read_only_notice").into_owned());
    true
}

/// Reduces asynchronous channel browse, Quick Switcher discovery, and join results.
pub(super) fn reduce_channel_lifecycle(
    state: &mut AppState,
    action: ChannelLifecycleAction,
) -> Vec<Effect> {
    match action {
        ChannelLifecycleAction::BrowseLoaded {
            generation,
            search_gen,
            channels,
        } => {
            apply_browse_result(state, generation, search_gen, Ok(channels));
            Vec::new()
        }
        ChannelLifecycleAction::BrowseFailed {
            generation,
            search_gen,
            message,
        } => {
            apply_browse_result(state, generation, search_gen, Err(message));
            Vec::new()
        }
        ChannelLifecycleAction::SwitcherChannelsLoaded {
            generation,
            search_gen,
            channels,
        } => {
            apply_switcher_channels(state, generation, search_gen, Some(channels));
            Vec::new()
        }
        ChannelLifecycleAction::SwitcherChannelsFailed {
            generation,
            search_gen,
        } => {
            apply_switcher_channels(state, generation, search_gen, None);
            Vec::new()
        }
        ChannelLifecycleAction::Joined {
            generation,
            channel,
            open_after_join,
        } => apply_channel_joined(state, generation, *channel, open_after_join),
        ChannelLifecycleAction::JoinFailed(generation, channel_id, message) => {
            apply_channel_join_failed(state, generation, channel_id, message)
        }
    }
}

fn apply_browse_result(
    state: &mut AppState,
    generation: u64,
    search_gen: u64,
    result: Result<Vec<Channel>, String>,
) {
    if generation == state.workspace_generation
        && let Overlay::BrowseChannels(modal) = &mut state.overlay
        && modal.search_gen == search_gen
    {
        modal.loading = false;
        match result {
            Ok(channels) => {
                modal.channels = channels;
                modal.error = None;
                modal.selected = 0;
            }
            Err(message) => {
                modal.channels.clear();
                modal.selected = 0;
                modal.error = Some(message);
            }
        }
    }
}

fn apply_switcher_channels(
    state: &mut AppState,
    generation: u64,
    search_gen: u64,
    channels: Option<Vec<Channel>>,
) {
    if generation != state.workspace_generation {
        return;
    }
    let matched = match &mut state.overlay {
        Overlay::QuickSwitcher(sw) if sw.search_gen == search_gen => {
            if let Some(list) = channels {
                sw.unjoined_channels = list;
            }
            sw.loading_unjoined = false;
            true
        }
        _ => false,
    };
    if !matched {
        return;
    }
    let count = match &state.overlay {
        Overlay::QuickSwitcher(sw) => state
            .filtered_switcher_items(&sw.query, &sw.unjoined_channels)
            .len(),
        _ => 0,
    };
    if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
        crate::state::clamp_list_index(&mut sw.selected, count);
    }
}

fn apply_channel_joined(
    state: &mut AppState,
    generation: u64,
    channel: Channel,
    open_after_join: bool,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let channel_id = channel.id;
    let safe_name = sanitize_terminal_text(channel_display_name(&channel));
    if state.joining_channel_id == Some(channel_id) {
        state.joining_channel_id = None;
    }
    if state
        .preview_channel
        .take_if(|ch| ch.id == channel_id)
        .is_some()
    {
        state.preview_return_channel_id = None;
        state.suppress_channel_read_receipt = false;
    }
    state.ensure_channel_entry(channel);

    let mut effects = Vec::new();
    if open_after_join {
        state.focus = FocusPane::Composer;
        state.sync_composer_focus();
        effects.extend(open_channel_by_id(state, channel_id));
    }
    state.set_info(t!("channel.joined_notice", name = safe_name.as_str()).into_owned());

    if let Some(server) = state.active_server() {
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
        }));
    }
    effects
}

fn apply_channel_join_failed(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if state.joining_channel_id == Some(channel_id) {
        state.joining_channel_id = None;
    }
    state.set_error(message);
    Vec::new()
}
