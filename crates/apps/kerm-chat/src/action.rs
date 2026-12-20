//! TEA actions, declarative effects, and top-level reducer dispatch.

mod attach;
mod channel_notify;
#[cfg(test)]
mod channel_notify_tests;
mod commands;
mod composer_input;
mod composer_submit;
mod dm;
#[cfg(test)]
mod dm_tests;
mod drafts;
mod drafts_view;
#[cfg(test)]
mod drafts_view_tests;
mod effects;
#[cfg(test)]
mod ephemeral_tests;
mod focus;
#[cfg(test)]
mod focus_tests;
#[cfg(test)]
mod inline_complete_tests;
mod input;
mod jump;
mod keymap_cmd;
mod media;
mod meet;
mod messages_input;
mod mouse;
mod mute;
mod notify;
#[cfg(test)]
mod notify_tests;
mod onboarding;
mod overlays;
pub(crate) mod params;
mod post_items_picker;
#[cfg(test)]
mod post_items_picker_tests;
mod reactions;
mod realtime;
mod schedule_modal;
mod scheduled;
mod search;
#[cfg(test)]
mod search_tests;
mod server_cmd;
#[cfg(test)]
mod server_cmd_tests;
mod status_cmd;
mod switcher;
#[cfg(test)]
mod tests;
mod thread;
mod thread_composer;
#[cfg(test)]
mod thread_slash_tests;
mod threads_view;
#[cfg(test)]
mod threads_view_tests;
mod types;
mod update;
#[cfg(test)]
mod update_tests;
mod workspace;

pub(crate) use self::{
    drafts::{DraftClearPolicy, DraftDeleteFailure, flush_active_drafts},
    effects::{
        Effect, MediaEffect, PostEffect, QueryEffect, SendAttachmentsParams, SessionEffect,
        StatusEffect,
    },
    meet::{MeetAction, MeetEffect, MeetLaunchRequest},
    scheduled::ScheduledAction,
    types::{
        Action, ClipboardTarget, DmAction, MediaAction, PostAction, ReplyOrigin, SearchAction,
        SentPost, ThreadAction, WorkspaceAction, WorkspaceSnapshot, WorkspaceSwitchOutcome,
    },
};
use crate::state::{AppState, LoadedPostPage};

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => with_focus_recovery(state, |s| input::handle_key(s, key)),
        Action::Mouse(mouse) => with_focus_recovery(state, |s| mouse::handle_mouse(s, mouse)),
        Action::Paste(text) => with_focus_recovery(state, |s| input::handle_paste(s, &text)),
        Action::FocusChanged(focused) => {
            state.terminal_focused = focused;
            if focused {
                focus_regained_effects(state)
            } else {
                Vec::new()
            }
        }
        Action::Realtime { generation, event } => {
            realtime::handle_realtime(state, generation, event)
        }
        Action::Tick => handle_tick(state),
        Action::Workspace(action) => reduce_workspace(state, action),
        Action::Post(action) => reduce_post(state, action),
        Action::Thread(action) => thread::reduce_thread(state, action),
        Action::Media(action) => media::reduce_media(state, action),
        Action::Search(action) => search::reduce_search(state, action),
        Action::Dm(action) => dm::reduce_dm(state, action),
        Action::Meet(action) => meet::reduce_meet(state, action),
        Action::Scheduled(action) => scheduled::reduce_scheduled(state, action),
    }
}

fn with_focus_recovery(
    state: &mut AppState,
    run: impl FnOnce(&mut AppState) -> Vec<Effect>,
) -> Vec<Effect> {
    let regained_focus = !state.terminal_focused;
    state.terminal_focused = true;
    let mut effects = run(state);
    if regained_focus && !state.should_quit {
        effects.extend(focus_regained_effects(state));
    }
    effects
}

fn focus_regained_effects(state: &mut AppState) -> Vec<Effect> {
    let mut effects = workspace::maybe_emit_read_receipt(state);
    if matches!(
        state.connection_state,
        kerm_chat_rt::ConnectionState::Connected
            | kerm_chat_rt::ConnectionState::Reconnecting { .. }
    ) {
        effects.push(Effect::Session(SessionEffect::WakeRealtime));
    }
    effects
}

fn handle_tick(state: &mut AppState) -> Vec<Effect> {
    state.prune_expired_typing();
    if state.is_loading() || state.is_thread_loading() || state.needs_tick() {
        state.spinner_frame = state.spinner_frame.wrapping_add(1);
    }
    search::tick_search_debounce(state)
}

fn reduce_workspace(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::Loaded {
            generation,
            snapshot,
        } => workspace::apply_workspace(state, generation, *snapshot),
        WorkspaceAction::SwitchCompleted(outcome) => {
            workspace::handle_workspace_switch(state, outcome)
        }
        WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot,
        } => workspace::apply_channels_refresh(state, generation, *snapshot),
        WorkspaceAction::StatusesRefreshed {
            generation,
            statuses,
        } => workspace::apply_statuses_refresh(state, generation, statuses),
        WorkspaceAction::StatusUpdated { generation, status } => {
            status_cmd::apply_status_updated(state, generation, status)
        }
        WorkspaceAction::CustomStatusUpdated { generation, status } => {
            status_cmd::apply_custom_status_updated(state, generation, status)
        }
        other => reduce_workspace_updates(state, other),
    }
}

fn reduce_workspace_updates(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::ChannelNotifyPropsUpdated {
            generation,
            request,
            origin,
        } => channel_notify::apply_channel_notify_props_updated(state, generation, request, origin),
        WorkspaceAction::ChannelNotifyPropsFailed {
            generation,
            channel_id,
            message,
        } => channel_notify::apply_channel_notify_props_failed(
            state, generation, channel_id, message,
        ),
        WorkspaceAction::CategoryMuteUpdated {
            generation,
            category,
        } => mute::apply_category_mute_updated(state, generation, category),
        WorkspaceAction::MarkViewedFailed {
            channel_id,
            post_id,
        } => {
            state.rollback_read_receipt(channel_id, post_id);
            Vec::new()
        }
        WorkspaceAction::AuthFailed {
            generation,
            reason,
            env_path_display,
        } => workspace::handle_auth_failed(state, generation, reason, env_path_display),
        WorkspaceAction::LoggedOut {
            generation,
            message,
            is_error,
            env_path_display,
        } => workspace::handle_logged_out(state, generation, message, is_error, env_path_display),
        WorkspaceAction::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        } => workspace::handle_api_error(state, generation, channel_id, request_id, message),
        other => server_cmd::reduce_server_cmd_or_config(state, other),
    }
}

fn reduce_post(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::ChannelLoaded {
            channel_id,
            request_id,
            posts,
            users,
            reset_scroll,
            is_around,
        } => {
            state.apply_post_list(
                LoadedPostPage {
                    channel_id,
                    request_id,
                    posts,
                    users,
                    is_around,
                },
                reset_scroll,
            );
            workspace::maybe_emit_read_receipt(state)
        }
        PostAction::OlderLoaded {
            channel_id,
            request_id,
            posts,
            users,
        } => reduce_paged_posts_loaded(state, channel_id, request_id, (posts, users), false),
        PostAction::NewerLoaded {
            channel_id,
            request_id,
            posts,
            users,
        } => reduce_paged_posts_loaded(state, channel_id, request_id, (posts, users), true),
        other => reduce_post_mutation_or_failure(state, other),
    }
}

fn reduce_post_mutation_or_failure(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::OlderFailed {
            channel_id,
            request_id,
            message,
        } => {
            messages_input::handle_paged_posts_failed(state, channel_id, request_id, message, false)
        }
        PostAction::NewerFailed {
            channel_id,
            request_id,
            message,
        } => {
            messages_input::handle_paged_posts_failed(state, channel_id, request_id, message, true)
        }
        PostAction::Sent { generation, sent } => reduce_post_sent(state, generation, *sent),
        PostAction::Updated(post) => reduce_post_updated(state, *post),
        PostAction::Deleted {
            channel_id,
            post_id,
        } => reduce_post_deleted(state, channel_id, post_id),
        PostAction::ReactionAdded(reaction) => {
            state.apply_reaction_added(&reaction);
            Vec::new()
        }
        PostAction::ReactionRemoved {
            post_id,
            user_id,
            emoji_name,
        } => {
            state.apply_reaction_removed(post_id, user_id, &emoji_name);
            Vec::new()
        }
        PostAction::DraftDeleteFailed(failure) => {
            drafts::handle_draft_delete_failed(state, *failure)
        }
        PostAction::ForJumpLoaded { generation, result } => {
            jump::apply_post_for_jump_loaded(state, generation, result)
        }
        PostAction::ChannelLoaded { .. }
        | PostAction::OlderLoaded { .. }
        | PostAction::NewerLoaded { .. } => Vec::new(),
    }
}

fn reduce_paged_posts_loaded(
    state: &mut AppState,
    channel_id: uuid::Uuid,
    request_id: u64,
    (posts, users): (
        kerm_chat_api::models::post::PostList,
        Vec<kerm_chat_api::models::user::User>,
    ),
    is_newer: bool,
) -> Vec<Effect> {
    let page = LoadedPostPage {
        channel_id,
        request_id,
        posts,
        users,
        is_around: false,
    };
    if is_newer {
        state.append_newer_posts(page);
        workspace::maybe_emit_read_receipt(state)
    } else {
        state.prepend_older_posts(page);
        Vec::new()
    }
}

fn reduce_post_sent(state: &mut AppState, generation: u64, sent: SentPost) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let channel_id = sent.post.channel_id;
    let sent_message = sent.post.message.clone();
    if state.drafts.protected_channel_draft == Some(channel_id) {
        state.drafts.protected_channel_draft = None;
    }
    state.upsert_post(sent.post);
    let mut effects = drafts::clear_sent_draft_if_unchanged(
        state,
        channel_id,
        None,
        &sent.draft_policy,
        &sent_message,
    );
    effects.extend(workspace::maybe_emit_read_receipt(state));
    effects
}

fn reduce_post_updated(
    state: &mut AppState,
    post: kerm_chat_api::models::post::Post,
) -> Vec<Effect> {
    state.upsert_post(post);
    state.set_info(rust_i18n::t!("messages.edit_saved").into_owned());
    Vec::new()
}

fn reduce_post_deleted(
    state: &mut AppState,
    channel_id: uuid::Uuid,
    post_id: uuid::Uuid,
) -> Vec<Effect> {
    if state.active_channel_id == Some(channel_id) {
        state.remove_post_by_id(post_id);
    }
    state.set_info(rust_i18n::t!("messages.deleted").into_owned());
    Vec::new()
}
