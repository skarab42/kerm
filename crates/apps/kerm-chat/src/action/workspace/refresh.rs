//! Incremental workspace refresh handlers (channels, statuses, user profiles, custom emojis).

use std::collections::HashMap;

use kerm_chat_api::{
    Subdomain,
    models::{
        emoji::CustomEmoji,
        user::{CurrentUser, PresenceState, User},
    },
};
use kerm_chat_core::loader::ChannelsRefreshSnapshot;
use uuid::Uuid;

use super::{ChannelCatalog, apply_channel_catalog, decode_custom_status, open_channel_by_id};
use crate::{
    action::{Effect, QueryEffect, notify},
    state::AppState,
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

pub(crate) fn apply_channels_refresh(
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
    if let Some(title) = notify::sync_window_title(state) {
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

pub(crate) fn apply_statuses_refresh(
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

pub(crate) fn apply_me_refresh(
    state: &mut AppState,
    generation: u64,
    me: CurrentUser,
) -> Vec<Effect> {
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

pub(crate) fn apply_users_refresh(
    state: &mut AppState,
    generation: u64,
    users: Vec<User>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.insert_users(users);
    state.rebuild_sidebar();
    Vec::new()
}

pub(crate) fn apply_custom_emojis_refresh(
    state: &mut AppState,
    generation: u64,
    emojis: Vec<CustomEmoji>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.custom_emojis = emojis;
    Vec::new()
}

pub(crate) fn apply_deleted_posts_refresh(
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
