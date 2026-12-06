//! Workspace bootstrap, channel switching, read receipts, and async error transitions.

use std::collections::HashMap;

use kchat_api::models::user::PresenceState;
use kchat_realtime::WorkspaceSubscription;
use uuid::Uuid;

use super::{Effect, WorkspaceSnapshot};
use crate::{
    loader::ChannelsRefreshSnapshot,
    state::{AppState, FocusPane, LoadStatus, OnboardingState, Overlay, PaginationState, Screen},
};

pub(super) fn handle_older_posts_failed(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    message: String,
) -> Vec<Effect> {
    if state.active_channel_id == Some(channel_id) && state.older_posts_request_id == request_id {
        state.pagination = PaginationState::HasMore;
        state.posts_revision = state.posts_revision.wrapping_add(1);
        state.set_error(message);
    }
    Vec::new()
}

pub(super) fn apply_channels_refresh(
    state: &mut AppState,
    snapshot: ChannelsRefreshSnapshot,
) -> Vec<Effect> {
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|m| (m.channel_id, m))
        .collect();
    state.categories = snapshot.categories;
    for user in snapshot.users {
        state.users.insert(user.id, user);
    }
    state.statuses.extend(snapshot.statuses);
    state.rebuild_sidebar();
    Vec::new()
}

pub(super) fn apply_statuses_refresh(
    state: &mut AppState,
    statuses: HashMap<Uuid, PresenceState>,
) -> Vec<Effect> {
    state.statuses.extend(statuses);
    state.rebuild_sidebar();
    Vec::new()
}

pub(super) fn handle_api_error(
    state: &mut AppState,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
    message: String,
) -> Vec<Effect> {
    if let Some(target_channel) = channel_id
        && state.active_channel_id != Some(target_channel)
    {
        return Vec::new();
    }
    if let Some(req_id) = request_id
        && req_id != state.posts_request_id
    {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.set_error(message);
    Vec::new()
}

pub(super) fn handle_auth_failed(
    state: &mut AppState,
    reason: String,
    env_path_display: String,
) -> Vec<Effect> {
    state.load_status = LoadStatus::Ready;
    match &mut state.screen {
        Screen::Onboarding(onboarding) => {
            onboarding.verifying = false;
            onboarding.error = Some(reason);
            Vec::new()
        }
        Screen::Chat => {
            state.screen = Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                Some(reason),
            )));
            vec![Effect::StopRealtime]
        }
    }
}

pub(super) fn apply_workspace(state: &mut AppState, snapshot: WorkspaceSnapshot) -> Vec<Effect> {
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

    state.screen = Screen::Chat;
    state.focus = FocusPane::Composer;
    state.servers = snapshot.servers;
    state.active_server_idx = snapshot.active_server_idx;
    state.me = Some(snapshot.me);
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|member| (member.channel_id, member))
        .collect();
    state.categories = snapshot.categories;
    state.users = snapshot
        .users
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    state.statuses = snapshot.statuses;
    state.load_status = LoadStatus::Ready;
    state.resync_on_reconnect = false;
    state.clear_banner();
    state.overlay = Overlay::None;
    state.rebuild_sidebar();

    let mut effects = Vec::new();
    if let Some(sub) = realtime_sub {
        effects.push(Effect::StartRealtime(sub));
    }
    effects.extend(open_selected_channel(state));
    effects
}

pub(super) fn maybe_emit_read_receipt(state: &mut AppState) -> Vec<Effect> {
    let Some((channel_id, post_id)) = state.take_pending_read_receipt() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::MarkChannelViewed {
        subdomain: server.name.clone(),
        channel_id,
        post_id,
    }]
}

pub(super) fn open_selected_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.selected_channel_id() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();

    state.active_channel_id = Some(channel_id);
    state.posts.clear();
    state.posts_revision = state.posts_revision.wrapping_add(1);
    state.oldest_post_id = None;
    state.pagination = PaginationState::Exhausted;
    state.next_older_posts_request_id();
    state.typing_users.clear();
    state.has_limitation = false;
    state.scroll_from_bottom = 0;
    state.last_max_scroll.set(0);
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
    state.sync_composer_placeholder();
    let request_id = state.next_posts_request_id();

    vec![
        Effect::WatchChannel {
            subdomain: subdomain.clone(),
            channel_id,
        },
        Effect::LoadChannelPosts {
            subdomain,
            channel_id,
            request_id,
            reset_scroll: true,
        },
    ]
}
