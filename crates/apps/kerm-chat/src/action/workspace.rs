//! Workspace bootstrap, channel switching, read receipts, and async error transitions.

mod switching;

use std::collections::HashMap;

use kerm_chat_api::{
    PostPageCursor,
    models::{
        post::Post,
        thread::ThreadSummary,
        user::{CustomStatus, PresenceState, UserStatus},
    },
};
use kerm_chat_rt::{ConnectionState, WorkspaceSubscription};
use rust_i18n::t;
pub(super) use switching::{handle_workspace_switch, switch_to_workspace};
use uuid::Uuid;

use super::{
    Effect, PostEffect, PostLoadParams, QueryEffect, SessionEffect, ThreadLoadParams,
    WorkspaceSnapshot,
    drafts::{flush_active_drafts, sync_thread_draft},
};
use crate::{
    format::presence_label,
    loader::ChannelsRefreshSnapshot,
    state::{AppState, FocusPane, LoadStatus, OnboardingState, Overlay, RealtimeSyncState, Screen},
};

pub(super) fn apply_channels_refresh(
    state: &mut AppState,
    generation: u64,
    snapshot: ChannelsRefreshSnapshot,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|m| (m.channel_id, m))
        .collect();
    state.categories = snapshot.categories;
    state.category_order = snapshot.category_order;
    state.unread_threads = snapshot.unread_threads;
    state.insert_users(snapshot.users);
    state.statuses.extend(snapshot.statuses);
    state.rebuild_sidebar();
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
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

pub(super) fn apply_status_updated(
    state: &mut AppState,
    generation: u64,
    updated: UserStatus,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let label = presence_label(&updated.status);
    state.statuses.insert(updated.user_id, updated.status);
    state.rebuild_sidebar();
    state.set_info(t!("cmd.status_updated", status = label.as_str()).into_owned());
    Vec::new()
}

pub(super) fn apply_custom_status_updated(
    state: &mut AppState,
    generation: u64,
    status: Option<CustomStatus>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let msg = if status.is_some() {
        t!("cmd.custom_status_updated").into_owned()
    } else {
        t!("cmd.custom_status_cleared").into_owned()
    };
    state.my_custom_status = status;
    state.set_info(msg);
    Vec::new()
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

pub(super) fn handle_auth_failed(
    state: &mut AppState,
    generation: u64,
    reason: String,
    env_path_display: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.next_workspace_generation();
    match &mut state.screen {
        Screen::Onboarding(onboarding) => {
            onboarding.verifying = false;
            onboarding.error = Some(reason);
            Vec::new()
        }
        Screen::Chat => {
            state.isolate_input_history();
            state.channel_entries.clear();
            state.screen = Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                Some(reason),
            )));
            let mut effects = vec![Effect::Session(SessionEffect::StopRealtime)];
            if let Some(title_effect) = super::notify::clear_window_title(state) {
                effects.push(title_effect);
            }
            effects
        }
    }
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
    state.screen = Screen::Chat;
    state.focus = FocusPane::Composer;
    state.servers = snapshot.servers;
    state.active_server_idx = snapshot.active_server_idx;
    state.my_custom_status = decode_custom_status(&snapshot.me);
    state.me = Some(snapshot.me);
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|m| (m.channel_id, m))
        .collect();
    state.categories = snapshot.categories;
    state.category_order = snapshot.category_order;
    state.unread_threads = snapshot.unread_threads;
    state.set_drafts(snapshot.drafts);
    state.flagged_post_ids = snapshot.flagged_post_ids;
    state.custom_emojis = snapshot.custom_emojis;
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
    state.my_custom_status = None;
    state.unread_threads.clear();
    state.drafts.clear();
    state.flagged_post_ids.clear();
    state.bookmark_request_ids.clear();
    state.custom_emojis.clear();
    state.selected_row = 0;
    state.reset_active_channel_state();
    state.next_posts_request_id();
    state.last_viewed_post.clear();
    state.connection_state = ConnectionState::Disconnected;
    state.realtime_sync = RealtimeSyncState::Synced;
}

pub(super) fn maybe_emit_read_receipt(state: &mut AppState) -> Vec<Effect> {
    if !state.terminal_focused {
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

/// Opens a thread selected from the sidebar's `UNREAD THREADS` section, switching channels if needed.
pub(super) fn open_thread_from_summary(
    state: &mut AppState,
    summary: &ThreadSummary,
) -> Vec<Effect> {
    let channel_id = summary.post.channel_id;
    let mut effects = Vec::new();
    if state.active_channel_id != Some(channel_id) {
        effects.extend(open_channel_by_id(state, channel_id));
    }
    let Some(server) = state.active_server() else {
        return effects;
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post = state
        .stream
        .posts
        .iter()
        .find(|p| p.id == summary.id)
        .cloned()
        .unwrap_or_else(|| Post {
            id: summary.post.id,
            channel_id,
            user_id: summary.post.user_id,
            root_id: None,
            message: summary.post.message.clone(),
            kind: None,
            create_at: summary.post.create_at,
            update_at: None,
            edit_at: None,
            delete_at: None,
            is_pinned: false,
            reply_count: summary.reply_count,
            last_reply_at: Some(summary.last_reply_at),
            file_ids: Vec::new(),
            props: summary.post.props.clone(),
            metadata: None,
        });
    effects.extend(sync_thread_draft(state));
    let request_id = state.open_thread(channel_id, root_post);
    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id: summary.id,
            from_post: None,
            request_id,
        },
    )));
    effects
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::{server::Server, thread::ThreadSummary};
    use kerm_tui::ThemePreset;
    use uuid::Uuid;

    use super::open_thread_from_summary;
    use crate::state::AppState;

    #[test]
    fn open_thread_from_summary_preserves_webhook_props_on_fallback_root_post()
    -> Result<(), serde_json::Error> {
        let mut state = AppState::new(ThemePreset::Charm);
        let server: Server = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(1),
            "name": "acme",
            "display_name": "Acme",
            "team_id": Uuid::from_u128(2)
        }))?;
        state.servers = vec![server];
        let ch_id = Uuid::from_u128(10);
        let root_id = Uuid::from_u128(20);
        state.active_channel_id = Some(ch_id);

        let summary: ThreadSummary = serde_json::from_value(serde_json::json!({
            "id": root_id,
            "reply_count": 3,
            "last_reply_at": 1_700_000_050_000_u64,
            "unread_replies": 1,
            "post": {
                "id": root_id,
                "channel_id": ch_id,
                "user_id": Uuid::from_u128(30),
                "message": "",
                "create_at": 1_700_000_000_000_u64,
                "props": {
                    "attachments": [{ "title": "[FIRING:1] DiskFull" }]
                }
            }
        }))?;

        let _effects = open_thread_from_summary(&mut state, &summary);
        let root_summary = state
            .thread
            .as_deref()
            .and_then(|panel| panel.root_post())
            .and_then(kerm_chat_api::models::post::Post::attachment_summary);
        assert_eq!(root_summary.as_deref(), Some("[FIRING:1] DiskFull"));
        Ok(())
    }
}
