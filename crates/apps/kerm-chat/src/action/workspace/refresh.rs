//! Incremental workspace refresh handlers (channels, statuses, profiles, emojis, drafts, servers, conferences).

use std::collections::HashMap;

use kerm_chat_api::{
    Subdomain,
    models::{
        server::Server,
        user::{CurrentUser, PresenceState},
    },
};
use kerm_chat_core::loader::ChannelsRefreshSnapshot;
use uuid::Uuid;

use super::{ChannelCatalog, apply_channel_catalog, decode_custom_status, open_channel_by_id};
use crate::{
    action::{Effect, QueryEffect, SessionEffect, WorkspaceAction, notify},
    state::{AppState, FocusPane},
};

pub(crate) fn start_active_server_refresh(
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

pub(crate) fn apply_refresh_action(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot,
        } => apply_channels_refresh(state, generation, *snapshot),
        WorkspaceAction::StatusesRefreshed {
            generation,
            statuses,
        } => apply_statuses_refresh(state, generation, statuses),
        WorkspaceAction::MeRefreshed { generation, me } => apply_me_refresh(state, generation, *me),
        WorkspaceAction::UsersRefreshed { generation, users } => {
            apply_if_current(state, generation, |s| {
                s.insert_users(users);
                s.rebuild_sidebar();
            })
        }
        WorkspaceAction::CustomEmojisRefreshed { generation, emojis } => {
            apply_if_current(state, generation, |s| s.custom_emojis = emojis)
        }
        WorkspaceAction::DeletedPostsRefreshed {
            generation,
            channel_id,
            post_ids,
        } => apply_deleted_posts_refresh(state, generation, channel_id, &post_ids),
        WorkspaceAction::DraftsRefreshed { generation, drafts } => {
            apply_if_current(state, generation, |s| {
                s.set_drafts(drafts);
                s.rebuild_sidebar();
            })
        }
        WorkspaceAction::ServersRefreshed {
            generation,
            servers,
        } => apply_servers_refresh(state, generation, servers),
        WorkspaceAction::ConferencesRefreshed {
            generation,
            conferences,
        } => apply_if_current(state, generation, |s| s.active_conferences = conferences),
        _ => Vec::new(),
    }
}

fn apply_if_current(
    state: &mut AppState,
    generation: u64,
    update: impl FnOnce(&mut AppState),
) -> Vec<Effect> {
    if generation == state.workspace_generation {
        update(state);
    }
    Vec::new()
}

fn apply_channels_refresh(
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
    let mut effects = promote_joined_preview_channel(state);
    effects.extend(fallback_if_active_channel_removed(state));
    if let Some(title) = notify::sync_window_title(state) {
        effects.push(title);
    }
    effects
}

fn promote_joined_preview_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(preview_id) = state
        .preview_channel
        .as_ref()
        .map(|ch| ch.id)
        .filter(|&id| state.has_channel_entry(id))
    else {
        return Vec::new();
    };
    state.preview_channel = None;
    state.preview_return_channel_id = None;
    if state.joining_channel_id == Some(preview_id) {
        state.joining_channel_id = None;
    }
    state.suppress_channel_read_receipt = false;
    state.sync_composer_placeholder();
    state.sync_composer_focus();
    if state.active_channel_id == Some(preview_id)
        && let Some(server) = state.active_server()
    {
        return vec![Effect::Session(SessionEffect::WatchChannel {
            subdomain: server.name.clone(),
            channel_id: preview_id,
        })];
    }
    Vec::new()
}

/// Closes any open thread belonging to `channel_id` and, if `channel_id` is currently active,
/// switches to the first remaining visible channel (or clears active channel state if none remain).
pub(in crate::action) fn fallback_from_removed_channel(
    state: &mut AppState,
    channel_id: Uuid,
) -> Vec<Effect> {
    if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.channel_id == channel_id)
    {
        state.thread = None;
        if matches!(
            state.focus,
            FocusPane::ThreadMessages | FocusPane::ThreadComposer
        ) {
            state.focus = FocusPane::Composer;
        }
    }

    if state.active_channel_id != Some(channel_id) {
        return Vec::new();
    }
    if let Some(fallback_id) = state.channel_entries.first().map(|e| e.channel.id) {
        open_channel_by_id(state, fallback_id)
    } else {
        state.active_channel_id = None;
        state.reset_active_channel_state();
        state.sync_composer_placeholder();
        state.sync_composer_focus();
        Vec::new()
    }
}

fn fallback_if_active_channel_removed(state: &mut AppState) -> Vec<Effect> {
    let Some(active_id) = state.active_channel_id else {
        return Vec::new();
    };
    if state.has_channel_entry(active_id)
        || state
            .preview_channel
            .as_ref()
            .is_some_and(|ch| ch.id == active_id)
    {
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

fn apply_statuses_refresh(
    state: &mut AppState,
    generation: u64,
    statuses: HashMap<Uuid, PresenceState>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.statuses.extend(statuses);
    state.rebuild_sidebar();
    notify::sync_window_title(state).into_iter().collect()
}

fn apply_me_refresh(state: &mut AppState, generation: u64, me: CurrentUser) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.my_custom_status = decode_custom_status(&me);
    state.me = Some(me);
    state.stream.bump_revision();
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.bump_revision();
    }
    state.rebuild_sidebar();
    Vec::new()
}

fn apply_deleted_posts_refresh(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    post_ids: &[Uuid],
) -> Vec<Effect> {
    if generation != state.workspace_generation || post_ids.is_empty() {
        return Vec::new();
    }
    if state.active_channel_id == Some(channel_id) {
        for &post_id in post_ids {
            state.remove_post_by_id(post_id);
        }
    } else if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.channel_id == channel_id)
    {
        for &post_id in post_ids {
            state.remove_open_thread_post_by_id(post_id);
        }
    }
    Vec::new()
}

fn apply_servers_refresh(
    state: &mut AppState,
    generation: u64,
    servers: Vec<Server>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if servers.is_empty() {
        tracing::warn!("ignoring empty server list refresh to preserve active workspace");
        return Vec::new();
    }
    let active_id = state.active_server().map(|s| s.id);
    state.active_server_idx = active_id
        .and_then(|id| servers.iter().position(|s| s.id == id))
        .unwrap_or(0);
    state.servers = servers;
    Vec::new()
}
