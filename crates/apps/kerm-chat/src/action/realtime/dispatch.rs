//! Domain event scope routing for Pusher v7 real-time events.

use std::time::Instant;

use kerm_chat_api::Subdomain;
use kerm_chat_core::realtime::{
    extract_conversation_visibility_events, extract_deleted_post_target, extract_ephemeral_post,
    extract_event_acknowledgement, extract_event_channel_id, extract_event_post,
    extract_event_user_id, extract_show_unread_section_event, is_preference_event,
    is_scheduled_post_event, is_thread_meta_event, is_user_profile_event,
};
use kerm_chat_rt::{
    EVENT_CHANNEL_GROUP_ADDED, EVENT_CHANNEL_GROUP_REMOVED, EVENT_CHANNEL_MEMBER_UPDATED,
    EVENT_CHANNEL_UPDATED, EVENT_EMOJI_ADDED, EVENT_EPHEMERAL_MESSAGE,
    EVENT_PERSISTENT_NOTIFICATION_TRIGGERED, EVENT_POST_ACKNOWLEDGEMENT_ADDED,
    EVENT_POST_ACKNOWLEDGEMENT_REMOVED, EVENT_POST_DELETED, EVENT_POST_EDITED, EVENT_POSTED,
    EVENT_THREAD_FOLLOW_CHANGED, EVENT_THREAD_UPDATED, EVENT_USER_ADDED, EVENT_USER_REMOVED,
    EventScope,
};
use serde_json::Value;
use uuid::Uuid;

use super::{push_active_channel_refresh, push_open_thread_refresh, push_status_refresh};
use crate::{
    action::{
        Effect, QueryEffect, dm_visibility, notify, search, threads_view,
        workspace::fallback_from_removed_channel,
    },
    state::{AppState, MainView, Overlay},
};

pub(super) fn handle_realtime_scope(
    state: &mut AppState,
    scope: EventScope,
    event_name: &str,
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
            handle_realtime_posts_event(state, generation, subdomain, team_id, (event_name, data))
        }
        EventScope::Channels => handle_realtime_channels_event(
            state,
            generation,
            subdomain,
            team_id,
            (event_name, data),
        ),
        EventScope::Status => {
            handle_realtime_status_event(state, generation, subdomain, (event_name, data))
        }
    }
}

fn handle_realtime_channels_event(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    (event_name, data): (&str, Option<&Value>),
) -> Vec<Effect> {
    if event_name == EVENT_EMOJI_ADDED {
        return vec![Effect::Query(QueryEffect::RefreshCustomEmojis {
            generation,
            subdomain,
        })];
    }
    let mut effects = vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain,
        team_id,
    })];
    if is_preference_event(event_name) {
        if let Some(d) = data {
            apply_preference_sidebar_updates(state, event_name, d, &mut effects);
        }
        if let Some(flagged_effect) = search::refresh_flagged_posts_background(state) {
            effects.push(flagged_effect);
        }
    }
    if matches!(
        event_name,
        EVENT_CHANNEL_GROUP_ADDED
            | EVENT_CHANNEL_GROUP_REMOVED
            | EVENT_CHANNEL_MEMBER_UPDATED
            | EVENT_USER_ADDED
            | EVENT_USER_REMOVED
            | EVENT_CHANNEL_UPDATED
    ) {
        let event_channel = data.and_then(extract_event_channel_id);
        effects.extend(crate::action::channel_info::reload_open_channel_info(
            state,
            event_channel,
        ));
    }
    effects
}

fn apply_preference_sidebar_updates(
    state: &mut AppState,
    event_name: &str,
    data: &Value,
    effects: &mut Vec<Effect>,
) {
    let mut sidebar_dirty = if let Some(enabled) =
        extract_show_unread_section_event(event_name, data)
        && state.show_unread_section != enabled
    {
        state.show_unread_section = enabled;
        true
    } else {
        false
    };
    for update in extract_conversation_visibility_events(event_name, data) {
        if state.hidden_conversations.apply_visibility_update(update) {
            sidebar_dirty = true;
        }
    }
    if !sidebar_dirty {
        return;
    }
    state.rebuild_sidebar();
    if let Some(active_id) = state.active_channel_id
        && !state.is_previewing_channel()
        && !state.has_channel_entry(active_id)
    {
        effects.extend(fallback_from_removed_channel(state, active_id));
    }
    if let Some(thread_channel_id) = state.thread.as_deref().map(|t| t.session.channel_id)
        && !state.is_thread_previewing()
        && !state.has_channel_entry(thread_channel_id)
    {
        effects.extend(fallback_from_removed_channel(state, thread_channel_id));
    }
}

fn handle_realtime_status_event(
    state: &AppState,
    generation: u64,
    subdomain: Subdomain,
    (event_name, data): (&str, Option<&Value>),
) -> Vec<Effect> {
    if is_user_profile_event(event_name) {
        let target_user_id = data.and_then(extract_event_user_id);
        let me_id = state.me.as_ref().map(|m| m.id);
        let effect = match target_user_id {
            Some(user_id) if me_id != Some(user_id) => QueryEffect::RefreshUsers {
                generation,
                subdomain,
                user_ids: vec![user_id],
            },
            _ => QueryEffect::RefreshMe {
                generation,
                subdomain,
            },
        };
        return vec![Effect::Query(effect)];
    }
    let mut effects = Vec::new();
    push_status_refresh(state, generation, &subdomain, &mut effects);
    effects
}

fn handle_realtime_posts_event(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    (event_name, data): (&str, Option<&Value>),
) -> Vec<Effect> {
    if let Some(effects) =
        handle_realtime_posts_fast_path(state, generation, &subdomain, team_id, (event_name, data))
    {
        return effects;
    }
    let mut effects = vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain: subdomain.clone(),
        team_id,
    })];
    if let Some(payload) = data {
        apply_realtime_post_mutation(state, event_name, payload);
        if event_name == EVENT_POSTED
            && let Some(post) = extract_event_post(payload)
        {
            effects.extend(dm_visibility::auto_unhide_conversation(
                state,
                post.channel_id,
            ));
            if let Some(effect) = notify::maybe_notify_incoming_post(state, &post, Instant::now()) {
                effects.push(effect);
            }
        }
    }
    push_post_event_stream_refreshes(
        state,
        generation,
        subdomain,
        (event_name, data),
        &mut effects,
    );
    effects
}

fn handle_realtime_posts_fast_path(
    state: &mut AppState,
    generation: u64,
    subdomain: &Subdomain,
    team_id: Uuid,
    (event_name, data): (&str, Option<&Value>),
) -> Option<Vec<Effect>> {
    if event_name == EVENT_EPHEMERAL_MESSAGE {
        apply_realtime_ephemeral_message(state, data);
        return Some(Vec::new());
    }
    if matches!(
        event_name,
        EVENT_POST_ACKNOWLEDGEMENT_ADDED | EVENT_POST_ACKNOWLEDGEMENT_REMOVED
    ) {
        return Some(apply_realtime_acknowledgement(
            state,
            generation,
            subdomain.clone(),
            event_name,
            data,
        ));
    }
    if event_name == EVENT_PERSISTENT_NOTIFICATION_TRIGGERED {
        return Some(
            data.and_then(extract_event_post)
                .and_then(|post| notify::maybe_notify_persistent_notification(state, &post))
                .into_iter()
                .collect(),
        );
    }
    if is_scheduled_post_event(event_name) {
        let request_id = state.drafts_view.next_scheduled_request_id();
        return Some(vec![Effect::Query(QueryEffect::LoadScheduledPosts {
            generation,
            request_id,
            subdomain: subdomain.clone(),
            team_id,
        })]);
    }
    None
}

fn apply_realtime_ephemeral_message(state: &mut AppState, data: Option<&Value>) {
    if let Some(payload) = data
        && let Some(post) = extract_ephemeral_post(payload, crate::format::current_unix_ms())
    {
        state.inject_ephemeral_post(post);
    }
}

fn apply_realtime_acknowledgement(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    event_name: &str,
    data: Option<&Value>,
) -> Vec<Effect> {
    let Some(ack) = data.and_then(extract_event_acknowledgement) else {
        return Vec::new();
    };
    if event_name == EVENT_POST_ACKNOWLEDGEMENT_ADDED {
        if state.apply_acknowledgement_added_local(&ack) {
            let me_id = state.me.as_ref().map(|m| m.id);
            if !state.users.contains_key(&ack.user_id) && me_id != Some(ack.user_id) {
                return vec![Effect::Query(QueryEffect::RefreshUsers {
                    generation,
                    subdomain,
                    user_ids: vec![ack.user_id],
                })];
            }
        }
    } else {
        state.apply_acknowledgement_removed_local(ack.post_id, ack.user_id);
    }
    Vec::new()
}

fn push_post_event_stream_refreshes(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    (event_name, data): (&str, Option<&Value>),
    effects: &mut Vec<Effect>,
) {
    let is_thread_meta_event = is_thread_meta_event(event_name);
    let event_channel = data.and_then(extract_event_channel_id);
    if !is_thread_meta_event
        && let Some(channel_id) = state.active_channel_id
        && event_channel.is_none_or(|id| id == channel_id)
    {
        push_active_channel_refresh(state, generation, subdomain.clone(), channel_id, effects);
    }
    if !is_thread_meta_event
        && let Some(thread_ch) = state.thread.as_deref().map(|t| t.session.channel_id)
        && state.active_channel_id != Some(thread_ch)
        && event_channel.is_none_or(|id| id == thread_ch)
    {
        push_open_thread_refresh(state, generation, subdomain, thread_ch, effects);
    }
    if state.main_view == MainView::Threads {
        effects.extend(threads_view::refresh_threads_view(state));
    } else if matches!(
        event_name,
        EVENT_THREAD_FOLLOW_CHANGED | EVENT_THREAD_UPDATED
    ) {
        state.threads_view.inbox.mark_snapshot_stale();
    }
}

fn apply_realtime_post_mutation(state: &mut AppState, event_name: &str, data: &Value) {
    match event_name {
        EVENT_POST_EDITED => {
            if let Some(post) = extract_event_post(data) {
                state.apply_realtime_post_edit(&post);
                if let Overlay::PinnedPosts(modal) = &mut state.overlay {
                    modal.upsert_or_remove_from_edit(&post);
                }
            }
        }
        EVENT_POST_DELETED => {
            if let Some((channel_id, post_id)) = extract_deleted_post_target(data) {
                if state.is_channel_visible(channel_id) {
                    state.remove_post_by_id(post_id);
                }
                if let Overlay::PinnedPosts(modal) = &mut state.overlay {
                    modal.remove_post(channel_id, post_id);
                }
            }
        }
        _ => {}
    }
}
