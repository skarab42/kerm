//! Pusher v7 real-time event handling and post-disconnect resynchronization.

use kerm_chat_api::{PostPageCursor, Subdomain};
use kerm_chat_rt::{ConnectionState, EventScope, RealtimeEvent};
use serde_json::Value;
use tracing::warn;
use uuid::Uuid;

use super::{Effect, PostLoadParams, QueryEffect, SessionEffect, ThreadLoadParams};
use crate::state::{AppState, RealtimeSyncState};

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
            user_id,
        } => {
            state.record_typing(channel_id, user_id);
            Vec::new()
        }
        RealtimeEvent::Domain { scope, data, .. } => {
            handle_realtime_scope(state, scope, data.as_ref())
        }
        RealtimeEvent::Lagged { dropped } => {
            warn!(
                dropped,
                "realtime consumer lagged; resynchronizing active view"
            );
            build_reconnect_resync_effects(state)
        }
        RealtimeEvent::Warning(msg) => {
            warn!(warning = %msg, "realtime warning from Pusher session");
            Vec::new()
        }
        RealtimeEvent::Subscribed { channel } => handle_subscribed(state, &channel),
    }
}

fn is_workspace_subscription_channel(channel: &str) -> bool {
    !channel.starts_with("presence-channel.")
}

fn handle_subscribed(state: &mut AppState, channel: &str) -> Vec<Effect> {
    if state.realtime_sync != RealtimeSyncState::PendingInitialCatchup
        || !is_workspace_subscription_channel(channel)
    {
        return Vec::new();
    }
    state.realtime_sync = RealtimeSyncState::Synced;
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
    let effects = match &conn {
        ConnectionState::Reconnecting { .. } => {
            state.realtime_sync = RealtimeSyncState::PendingReconnectResync;
            state.typing_users.clear();
            Vec::new()
        }
        ConnectionState::Connected
            if state.realtime_sync == RealtimeSyncState::PendingReconnectResync =>
        {
            state.realtime_sync = RealtimeSyncState::Synced;
            build_reconnect_resync_effects(state)
        }
        ConnectionState::Connected
        | ConnectionState::Connecting
        | ConnectionState::Disconnected => Vec::new(),
    };
    state.connection_state = conn;
    effects
}

fn build_reconnect_resync_effects(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();

    let generation = state.workspace_generation;
    let mut effects = vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain: subdomain.clone(),
        team_id,
    })];
    push_status_refresh(state, generation, &subdomain, &mut effects);
    if let Some(channel_id) = state.active_channel_id {
        effects.push(Effect::Session(SessionEffect::WatchChannel {
            subdomain: subdomain.clone(),
            channel_id,
        }));
        push_active_channel_refresh(state, generation, subdomain, channel_id, &mut effects);
    }
    effects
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
        .filter(|t| t.channel_id == channel_id)
        .map(|t| t.root_post_id)
    else {
        return;
    };
    let request_id = state.next_thread_request_id();
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.request_id = request_id;
    }
    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: None,
            request_id,
        },
    )));
}

fn handle_realtime_scope(
    state: &mut AppState,
    scope: EventScope,
    data: Option<&Value>,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();

    let generation = state.workspace_generation;
    match scope {
        EventScope::Posts => {
            let mut effects = vec![Effect::Query(QueryEffect::RefreshChannels {
                generation,
                subdomain: subdomain.clone(),
                team_id,
            })];
            let event_channel = data.and_then(extract_event_channel_id);
            if let Some(channel_id) = state.active_channel_id
                && event_channel.is_none_or(|id| id == channel_id)
            {
                push_active_channel_refresh(state, generation, subdomain, channel_id, &mut effects);
            }
            effects
        }
        EventScope::Channels => vec![Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain,
            team_id,
        })],
        EventScope::Status => {
            let mut effects = Vec::new();
            push_status_refresh(state, generation, &subdomain, &mut effects);
            effects
        }
    }
}

fn extract_event_channel_id(data: &Value) -> Option<Uuid> {
    if let Some(id) = data
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        return Some(id);
    }
    let post = data.get("post")?;
    if let Some(id) = post
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        return Some(id);
    }
    post.as_str()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|val| {
            val.get("channel_id")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
        })
}
