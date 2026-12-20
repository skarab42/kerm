//! Workspace bootstrap, channel switching, read receipts, and async error transitions.

mod auth;
mod switching;

use std::collections::HashMap;

pub(super) use auth::{handle_auth_failed, handle_logged_out};
use kerm_chat_api::{
    PostPageCursor, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember},
        user::{CustomStatus, PresenceState},
    },
};
use kerm_chat_core::{
    command::collides_with_local,
    loader::{ChannelsRefreshSnapshot, UnreadThreadsTotals},
};
use kerm_chat_rt::{ConnectionState, WorkspaceSubscription};
pub(super) use switching::{handle_workspace_switch, switch_to_workspace};
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect, SessionEffect, WorkspaceSnapshot, drafts::flush_active_drafts,
    params::PostLoadParams,
};
use crate::state::{AppState, FocusPane, LoadStatus, MainView, Overlay, RealtimeSyncState, Screen};

struct ChannelCatalog {
    channels: Vec<Channel>,
    members: Vec<ChannelMember>,
    categories: Vec<ChannelCategory>,
    category_order: Vec<String>,
    unread_threads_totals: UnreadThreadsTotals,
}

fn apply_channel_catalog(state: &mut AppState, catalog: ChannelCatalog) {
    state.channels = catalog.channels;
    state.members = catalog
        .members
        .into_iter()
        .map(|m| (m.channel_id, m))
        .collect();
    state.categories = catalog.categories;
    state.category_order = catalog.category_order;
    state.apply_unread_threads_totals(
        catalog.unread_threads_totals.unread_threads,
        catalog.unread_threads_totals.unread_mentions,
    );
}

pub(super) fn start_active_server_refresh(
    state: &AppState,
) -> Option<(u64, Subdomain, Vec<Effect>)> {
    let server = state.active_server()?;
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let generation = state.workspace_generation;
    let effects = vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain: subdomain.clone(),
        team_id,
    })];
    Some((generation, subdomain, effects))
}

pub(super) fn apply_channels_refresh(
    state: &mut AppState,
    generation: u64,
    snapshot: ChannelsRefreshSnapshot,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    apply_channel_catalog(
        state,
        ChannelCatalog {
            channels: snapshot.channels,
            members: snapshot.members,
            categories: snapshot.categories,
            category_order: snapshot.category_order,
            unread_threads_totals: snapshot.unread_threads_totals,
        },
    );
    state.insert_users(snapshot.users);
    state.statuses.extend(snapshot.statuses);
    state.rebuild_sidebar();
    let mut effects = fallback_if_active_channel_removed(state);
    if let Some(title) = super::notify::sync_window_title(state) {
        effects.push(title);
    }
    effects
}

fn fallback_if_active_channel_removed(state: &mut AppState) -> Vec<Effect> {
    let Some(active_id) = state.active_channel_id else {
        return Vec::new();
    };
    if state.has_channel_entry(active_id) {
        return Vec::new();
    }
    state.active_channel_id = None;
    state.reset_active_channel_state();
    state.sync_composer_placeholder();
    state
        .selected_channel_id()
        .or_else(|| state.channel_entries.first().map(|e| e.channel.id))
        .map_or_else(Vec::new, |next_id| open_channel_by_id(state, next_id))
}

pub(super) fn apply_statuses_refresh(
    state: &mut AppState,
    generation: u64,
    statuses: HashMap<Uuid, PresenceState>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.statuses.extend(statuses);
    state.rebuild_sidebar();
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

pub(super) fn handle_api_error(
    state: &mut AppState,
    generation: u64,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation
        || channel_id.is_some_and(|ch| state.active_channel_id != Some(ch))
        || request_id.is_some_and(|id| id != state.posts_request_id)
    {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.pending_jump_post_id = None;
    state.set_error(message);
    Vec::new()
}

pub(super) fn apply_workspace(
    state: &mut AppState,
    generation: u64,
    snapshot: WorkspaceSnapshot,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let realtime_sub =
        snapshot
            .servers
            .get(snapshot.active_server_idx)
            .map(|srv| WorkspaceSubscription {
                subdomain: srv.name.clone(),
                team_id: srv.effective_team_id(),
                team_user_id: snapshot.me.id,
                ik_user_id: snapshot.me.user_id,
            });

    state.isolate_input_history_for_account(&snapshot.me);
    reset_workspace_channel_state(state);
    populate_workspace_snapshot(state, snapshot);

    let mut effects = Vec::new();
    if let Some(subscription) = realtime_sub {
        state.realtime_sync = RealtimeSyncState::PendingInitialCatchup;
        effects.push(Effect::Session(SessionEffect::StartRealtime {
            generation,
            subscription,
        }));
    }
    effects.extend(open_selected_channel(state));
    if let Some(title_effect) = super::notify::sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

fn populate_workspace_snapshot(state: &mut AppState, snapshot: WorkspaceSnapshot) {
    if let Screen::Onboarding(onboarding) = &state.screen
        && let Some(backend) = onboarding.target_backend()
    {
        state.auth_backend = backend;
    }
    state.screen = Screen::Chat;
    state.focus = FocusPane::Composer;
    state.servers = snapshot.servers;
    state.active_server_idx = snapshot.active_server_idx;
    state.my_custom_status = decode_custom_status(&snapshot.me);
    state.me = Some(snapshot.me);
    apply_channel_catalog(
        state,
        ChannelCatalog {
            channels: snapshot.channels,
            members: snapshot.members,
            categories: snapshot.categories,
            category_order: snapshot.category_order,
            unread_threads_totals: snapshot.unread_threads_totals,
        },
    );
    state.set_drafts(snapshot.drafts);
    state.scheduled.set_from_api(snapshot.scheduled_posts);
    state.flagged_post_ids = snapshot.flagged_post_ids;
    state.custom_emojis = snapshot.custom_emojis;
    state.server_commands = snapshot
        .server_commands
        .into_iter()
        .filter(|cmd| !collides_with_local(&cmd.name, crate::command::command_specs()))
        .collect();
    state.reminder_custom_date = snapshot.reminder_custom_date;
    state.users = snapshot.users.into_iter().map(|u| (u.id, u)).collect();
    state.statuses = snapshot.statuses;
    state.load_status = LoadStatus::Ready;
    state.clear_banner();
    if !matches!(state.overlay, Overlay::WhatsNew(_) | Overlay::Update(_)) {
        state.dismiss_overlay();
    }
    state.rebuild_sidebar();
    state.sync_composer_placeholder();
    state.sync_composer_focus();
}

fn decode_custom_status(me: &kerm_chat_api::models::user::CurrentUser) -> Option<CustomStatus> {
    me.custom_status().unwrap_or_else(|err| {
        tracing::warn!(error = %err, "failed to decode user customStatus payload");
        None
    })
}

fn reset_workspace_channel_state(state: &mut AppState) {
    state.active_channel_id = None;
    state.main_view = MainView::Channel;
    if matches!(state.focus, FocusPane::ThreadsList | FocusPane::DraftsList) {
        state.focus = FocusPane::Composer;
        state.sync_composer_focus();
    }
    state.my_custom_status = None;
    state.threads_view.reset();
    state.drafts_view.reset();
    state.drafts.clear();
    state.scheduled.clear();
    state.editing_scheduled = None;
    state.flagged_post_ids.clear();
    state.bookmark_request_ids.clear();
    state.custom_emojis.clear();
    state.server_commands.clear();
    state.reminder_custom_date = true;
    state.sidebar_rows.clear();
    state.selected_row = 0;
    state.reset_active_channel_state();
    state.next_posts_request_id();
    state.last_viewed_post.clear();
    state.connection_state = ConnectionState::Disconnected;
    state.realtime_sync = RealtimeSyncState::Synced;
}

pub(super) fn maybe_emit_read_receipt(state: &mut AppState) -> Vec<Effect> {
    if !state.terminal_focused || state.main_view != MainView::Channel {
        return Vec::new();
    }
    let Some((channel_id, post_id)) = state.take_pending_read_receipt() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::MarkChannelViewed {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        channel_id,
        post_id,
    })]
}

/// Selects `channel_id` in the sidebar (auto-expanding its section if collapsed) and opens it.
pub(super) fn open_channel_by_id(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let selection = state.select_channel_by_id(channel_id);
    let mut effects = selection
        .collapsed_sections_to_save
        .map(|saved| Effect::Session(SessionEffect::SaveCollapsedSections(saved)))
        .into_iter()
        .collect::<Vec<_>>();
    if selection.selected || state.has_channel_entry(channel_id) {
        effects.extend(open_channel(state, channel_id));
    }
    effects
}

pub(super) fn open_selected_channel(state: &mut AppState) -> Vec<Effect> {
    state
        .selected_channel_id()
        .map_or_else(Vec::new, |id| open_channel(state, id))
}

fn open_channel(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();

    let mut effects = flush_active_drafts(state);
    state.main_view = MainView::Channel;
    if matches!(state.focus, FocusPane::ThreadsList | FocusPane::DraftsList) {
        state.focus = FocusPane::Composer;
        state.sync_composer_focus();
    }
    state.active_channel_id = Some(channel_id);
    state.reset_active_channel_state();
    state.capture_unread_divider(channel_id);
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
    state.sync_composer_placeholder();
    state.restore_channel_draft(channel_id);
    let request_id = state.next_posts_request_id();

    effects.push(Effect::Session(SessionEffect::WatchChannel {
        subdomain: subdomain.clone(),
        channel_id,
    }));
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
