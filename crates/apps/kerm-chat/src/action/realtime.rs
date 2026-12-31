//! Pusher v7 real-time event handling and post-disconnect resynchronization.

mod dispatch;
mod preferences;

use kerm_chat_api::{PostPageCursor, Subdomain};
use kerm_chat_rt::{ConnectionState, RealtimeEvent};
use tracing::warn;
use uuid::Uuid;

use self::dispatch::handle_realtime_scope;
use super::{
    Effect, QueryEffect, SessionEffect,
    params::{PostLoadParams, ThreadLoadParams},
};
use crate::state::{AppState, MainView, Overlay};

pub(super) fn handle_realtime(
    state: &mut AppState,
    generation: u64,
    event: RealtimeEvent,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    match event {
        RealtimeEvent::Connection(conn) => handle_connection_state(state, conn),
        RealtimeEvent::Typing {
            channel_id,
            parent_id,
            user_id,
        } => {
            state.record_typing(channel_id, parent_id, user_id);
            Vec::new()
        }
        RealtimeEvent::Recording {
            channel_id,
            parent_id,
            user_id,
        } => {
            state.record_recording(channel_id, parent_id, user_id);
            Vec::new()
        }
        RealtimeEvent::Domain {
            scope,
            event_name,
            data,
            ..
        } => handle_realtime_scope(state, scope, &event_name, data.as_ref()),
        RealtimeEvent::Lagged { dropped } => {
            warn!(
                dropped,
                "realtime consumer lagged; resynchronizing active view"
            );
            let since_ms = state
                .realtime_sync
                .on_lagged(crate::format::current_unix_ms());
            build_reconnect_resync_effects(state, since_ms)
        }
        RealtimeEvent::Warning(msg) => {
            warn!(warning = %msg, "realtime warning from Pusher session");
            Vec::new()
        }
        RealtimeEvent::Subscribed { channel } => handle_subscribed(state, &channel),
    }
}

fn handle_subscribed(state: &mut AppState, channel: &str) -> Vec<Effect> {
    if !state
        .realtime_sync
        .on_subscribed(channel, crate::format::current_unix_ms())
    {
        return Vec::new();
    }
    let (Some(server), Some(channel_id)) = (state.active_server(), state.active_channel_id) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let mut effects = Vec::new();
    push_active_channel_refresh(state, generation, subdomain, channel_id, &mut effects);
    effects
}

fn handle_connection_state(state: &mut AppState, conn: ConnectionState) -> Vec<Effect> {
    let now_ms = crate::format::current_unix_ms();
    let effects = match &conn {
        ConnectionState::Reconnecting { .. } => {
            state.realtime_sync.on_reconnecting(now_ms);
            state.typing.clear();
            Vec::new()
        }
        ConnectionState::Connected => state
            .realtime_sync
            .on_connected(now_ms)
            .map_or_else(Vec::new, |since_ms| {
                build_reconnect_resync_effects(state, since_ms)
            }),
        ConnectionState::Connecting | ConnectionState::Disconnected => Vec::new(),
    };
    state.connection_state = conn;
    effects
}

fn build_reconnect_resync_effects(state: &mut AppState, since_ms: u64) -> Vec<Effect> {
    let Some((generation, subdomain, mut effects)) =
        super::workspace::start_active_server_refresh(state)
    else {
        return Vec::new();
    };
    push_workspace_resync_effects(state, generation, &subdomain, &mut effects);
    if let Some(channel_id) = state.active_channel_id {
        if !state.is_previewing_channel() {
            effects.push(Effect::Session(SessionEffect::WatchChannel {
                subdomain: subdomain.clone(),
                channel_id,
            }));
        }
        push_active_channel_refresh(
            state,
            generation,
            subdomain.clone(),
            channel_id,
            &mut effects,
        );
        effects.push(Effect::Query(QueryEffect::RefreshDeletedPosts {
            generation,
            subdomain: subdomain.clone(),
            channel_id,
            since_ms,
        }));
    }
    let cross_channel_thread = state
        .thread
        .as_deref()
        .map(|t| t.session.channel_id)
        .filter(|&thread_ch| state.active_channel_id != Some(thread_ch));
    if let Some(thread_ch) = cross_channel_thread {
        effects.push(Effect::Query(QueryEffect::RefreshDeletedPosts {
            generation,
            subdomain: subdomain.clone(),
            channel_id: thread_ch,
            since_ms,
        }));
    }
    if state.main_view == MainView::Threads {
        effects.extend(super::threads_view::refresh_threads_view(state));
        if let Some(thread_ch) = cross_channel_thread {
            push_open_thread_refresh(state, generation, subdomain, thread_ch, &mut effects);
        }
    } else {
        state.threads_view.inbox.mark_snapshot_stale();
    }
    effects
}

fn push_workspace_resync_effects(
    state: &mut AppState,
    generation: u64,
    subdomain: &Subdomain,
    effects: &mut Vec<Effect>,
) {
    push_status_refresh(state, generation, subdomain, effects);
    effects.extend(super::drafts_view::refresh_scheduled_posts(state));
    if let Some(flagged) = super::search::refresh_flagged_posts_background(state) {
        effects.push(flagged);
    }
    effects.push(Effect::Query(QueryEffect::RefreshCustomEmojis {
        generation,
        subdomain: subdomain.clone(),
    }));
    if matches!(state.overlay, Overlay::RemindersModal(_)) {
        effects.extend(super::reminders_modal::load_reminders_effect(state));
    }
    if matches!(state.overlay, Overlay::PinnedPosts(_)) {
        effects.extend(super::pinned_modal::reload_open_pinned_modal(state));
    }
    if matches!(state.overlay, Overlay::ChannelInfo(_)) {
        effects.extend(super::channel_info::reload_open_channel_info(state, None));
    }
    if let Some(team_id) = state
        .active_server()
        .map(kerm_chat_api::models::server::Server::effective_team_id)
    {
        effects.push(Effect::Query(QueryEffect::RefreshDrafts {
            generation,
            subdomain: subdomain.clone(),
            team_id,
        }));
    }
    effects.push(Effect::Query(QueryEffect::RefreshServers { generation }));
    effects.push(Effect::Query(QueryEffect::RefreshConferences {
        generation,
        subdomain: subdomain.clone(),
    }));
}

fn push_status_refresh(
    state: &AppState,
    generation: u64,
    subdomain: &Subdomain,
    effects: &mut Vec<Effect>,
) {
    let user_ids: Vec<Uuid> = state.statuses.keys().copied().collect();
    if !user_ids.is_empty() {
        effects.push(Effect::Query(QueryEffect::RefreshStatuses {
            generation,
            subdomain: subdomain.clone(),
            user_ids,
        }));
    }
}

fn push_active_channel_refresh(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    effects: &mut Vec<Effect>,
) {
    if !state.is_detached_from_live_tail() && state.pending_jump_post_id.is_none() {
        let request_id = state.next_posts_request_id();
        effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
            PostLoadParams {
                generation,
                subdomain: subdomain.clone(),
                channel_id,
                cursor: PostPageCursor::Latest,
                request_id,
                reset_scroll: false,
            },
        )));
    }
    push_open_thread_refresh(state, generation, subdomain, channel_id, effects);
}

fn push_open_thread_refresh(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    effects: &mut Vec<Effect>,
) {
    let Some(root_post_id) = state
        .thread
        .as_deref()
        .filter(|t| t.session.channel_id == channel_id)
        .map(|t| t.session.root_post_id)
    else {
        return;
    };
    let request_id = state.next_thread_request_id();
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.request_id = request_id;
    }
    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: None,
            request_id,
            coalesce: true,
        },
    )));
}
