//! Workspace bootstrap, channel switching, read receipts, and async error transitions.

mod auth;
mod refresh;
mod switching;

pub(super) use auth::{handle_auth_failed, handle_logged_out};
use kerm_chat_api::{
    PostPageCursor,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember, ChannelType},
        user::{CustomStatus, PresenceState, User},
    },
};
use kerm_chat_core::{
    command::collides_with_local, loader::UnreadThreadsTotals, messages::MediaCollapseState,
    sidebar::HiddenConversations,
};
use kerm_chat_rt::{ConnectionState, WorkspaceSubscription};
pub(super) use refresh::{
    apply_refresh_action, fallback_from_removed_channel, start_active_server_refresh,
};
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
    if state.sidebar_move.is_some() {
        state.deferred_channels_refresh = true;
    } else {
        state.categories = catalog.categories;
        state.category_order = catalog.category_order;
    }
    state.apply_unread_threads_totals(
        catalog.unread_threads_totals.unread_threads,
        catalog.unread_threads_totals.unread_mentions,
    );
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
        state.realtime_sync =
            RealtimeSyncState::pending_initial_catchup(crate::format::current_unix_ms());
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
    state.ephemeral_collapsed_sections.clear();
    state.sidebar_section_limits.clear();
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
    state.active_conferences = snapshot.active_conferences;
    state.server_commands = snapshot
        .server_commands
        .into_iter()
        .filter(|cmd| !collides_with_local(&cmd.name, crate::command::command_specs()))
        .collect();
    state.reminder_custom_date = snapshot.reminder_custom_date;
    state.sidebar_categories_limit = snapshot.sidebar_categories_limit;
    state.show_unread_section = snapshot.show_unread_section;
    state.hidden_conversations = snapshot.hidden_conversations;
    state.max_post_size = snapshot.max_post_size;
    state.has_image_proxy = snapshot.has_image_proxy;
    state.media_collapse = MediaCollapseState::new(snapshot.collapse_previews);
    finalize_workspace_load(state, snapshot.users, snapshot.statuses);
}

fn finalize_workspace_load(
    state: &mut AppState,
    users: Vec<User>,
    statuses: std::collections::HashMap<Uuid, PresenceState>,
) {
    state.users = users.into_iter().map(|u| (u.id, u)).collect();
    cache_authenticated_user(state);
    state.statuses = statuses;
    state.load_status = LoadStatus::Ready;
    state.clear_banner();
    if !matches!(state.overlay, Overlay::WhatsNew(_) | Overlay::Update(_)) {
        state.dismiss_overlay();
    }
    state.rebuild_sidebar();
    state.sync_composer_placeholder();
    state.sync_composer_focus();
}

fn cache_authenticated_user(state: &mut AppState) {
    let Some(me) = state.me.as_ref() else {
        return;
    };
    state.users.entry(me.id).or_insert_with(|| User {
        id: me.id,
        user_id: Some(me.user_id),
        username: me.username.clone(),
        first_name: me.first_name.clone(),
        last_name: me.last_name.clone(),
        nickname: me.nickname.clone(),
        is_bot: me.is_bot,
        delete_at: 0,
        public_picture_url: me.public_picture_url.clone(),
    });
}

fn decode_custom_status(me: &kerm_chat_api::models::user::CurrentUser) -> Option<CustomStatus> {
    me.custom_status().unwrap_or_else(|err| {
        tracing::warn!(error = %err, "failed to decode user customStatus payload");
        None
    })
}

fn reset_workspace_channel_state(state: &mut AppState) {
    state.active_channel_id = None;
    state.preview_channel = None;
    state.preview_return_channel_id = None;
    state.joining_channel_id = None;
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
    state.bookmark_requests.clear();
    state.pin_requests.clear();
    state.ack_requests.clear();
    state.custom_emojis.clear();
    state.active_conferences.clear();
    state.server_commands.clear();
    state.reminder_custom_date = true;
    state.sidebar_categories_limit = None;
    state.show_unread_section = false;
    state.hidden_conversations = HiddenConversations::default();
    state.max_post_size = kerm_chat_core::DEFAULT_MAX_POST_SIZE;
    state.has_image_proxy = false;
    state.media_collapse = MediaCollapseState::default();
    state.inline_images.clear();
    state.sidebar_unread_only = false;
    state.sidebar_rows.clear();
    state.selected_row = 0;
    state.sidebar_move = None;
    state.deferred_channels_refresh = false;
    state.channel_member_counts.clear();
    state.mention_search.clear();
    state.reset_active_channel_state();
    state.next_posts_request_id();
    state.last_viewed_post.clear();
    state.connection_state = ConnectionState::Disconnected;
    state.realtime_sync = RealtimeSyncState::synced();
}

pub(super) fn maybe_emit_read_receipt(state: &mut AppState) -> Vec<Effect> {
    if !state.terminal_focused
        || state.main_view != MainView::Channel
        || state.is_previewing_channel()
    {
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

/// Selects `channel_id` in the sidebar (auto-unhiding hidden DMs/GMs and auto-expanding
/// collapsed sections) and opens it.
pub(super) fn open_channel_by_id(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let mut effects = super::dm_visibility::auto_unhide_conversation(state, channel_id);
    let selection = state.select_channel_by_id(channel_id);
    effects.extend(super::mute::category_collapse_effects(
        state,
        selection.expanded_category,
    ));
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
    effects.extend(super::mention_search::cancel_mention_search_effect(state));
    activate_channel_view(state, channel_id);
    let request_id = state.next_posts_request_id();
    let should_load_stats = state
        .channels
        .iter()
        .find(|ch| ch.id == channel_id)
        .is_some_and(|ch| matches!(ch.kind, ChannelType::Public | ChannelType::Private))
        && !state.channel_member_counts.contains_key(&channel_id);

    effects.push(Effect::Session(SessionEffect::WatchChannel {
        subdomain: subdomain.clone(),
        channel_id,
    }));
    effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
        PostLoadParams {
            generation: state.workspace_generation,
            subdomain: subdomain.clone(),
            channel_id,
            cursor: PostPageCursor::Latest,
            request_id,
            reset_scroll: true,
        },
    )));
    if should_load_stats {
        effects.push(Effect::Query(QueryEffect::LoadChannelStats {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            broadcast_check_request_id: None,
        }));
    }
    effects
}

fn activate_channel_view(state: &mut AppState, channel_id: Uuid) {
    state.preview_channel = None;
    state.preview_return_channel_id = None;
    state.main_view = MainView::Channel;
    if matches!(state.focus, FocusPane::ThreadsList | FocusPane::DraftsList) {
        state.focus = FocusPane::Composer;
        state.sync_composer_focus();
    }
    state.set_active_channel_and_sync_filter(channel_id);
    state
        .realtime_sync
        .record_synced(crate::format::current_unix_ms());
    state.reset_active_channel_state();
    state.capture_unread_divider(channel_id);
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
    state.sync_composer_placeholder();
    state.restore_channel_draft(channel_id);
}
