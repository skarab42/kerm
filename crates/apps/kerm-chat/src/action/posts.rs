//! Post timeline, pagination, mutation, reaction, and reminder result reducers.

use kerm_chat_api::models::{
    post::{Post, PostList},
    user::User,
};
use uuid::Uuid;

use super::{
    Effect, PostAction, QueryEffect, SentPost, drafts, jump, messages_input, remind_picker,
    reminders_modal, workspace,
};
use crate::state::{AppState, LoadedPostPage};

/// Reduces asynchronous post loading, pagination, and post mutation results.
pub(super) fn reduce_post(state: &mut AppState, action: PostAction) -> Vec<Effect> {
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
            let mut effects = workspace::maybe_emit_read_receipt(state);
            effects.extend(super::media::schedule_inline_image_loads(state));
            effects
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
        other => reduce_reminder_or_unread_action(state, other),
    }
}

fn reduce_reminder_or_unread_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::ReminderSet {
            generation,
            post_id,
            target,
            result,
        } => remind_picker::handle_post_reminder_set(state, generation, post_id, target, result),
        PostAction::RemindersLoaded { generation, result } => {
            reminders_modal::handle_reminders_loaded(state, generation, result)
        }
        PostAction::ReminderDeleted {
            generation,
            reminder_id,
            result,
        } => reminders_modal::handle_reminder_deleted(state, generation, reminder_id, result),
        PostAction::MarkedUnread {
            generation,
            subdomain,
            team_id,
        } => reduce_post_marked_unread(state, generation, subdomain, team_id),
        PostAction::MarkUnreadFailed {
            generation,
            channel_id,
            prev_unread_divider_at,
            message,
        } => reduce_post_mark_unread_failed(
            state,
            generation,
            channel_id,
            prev_unread_divider_at,
            message,
        ),
        PostAction::MarkAllReadCompleted {
            generation,
            failed_count,
        } => super::mark_all_read::reduce_mark_all_read_completed(state, generation, failed_count),
        PostAction::SetPinnedSucceeded { .. }
        | PostAction::SetPinnedFailed(..)
        | PostAction::PinnedLoaded { .. }
        | PostAction::PinnedFailed(..) => reduce_pin_action(state, action),
        other => reduce_modal_post_action(state, other),
    }
}

fn reduce_modal_post_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::AcknowledgementCompleted { .. } => reduce_ack_action(state, action),
        PostAction::Forwarded { .. } | PostAction::ForwardFailed { .. } => {
            super::forward_modal::reduce_forward_action(state, action)
        }
        PostAction::ThreadMoved { .. } | PostAction::MoveThreadFailed { .. } => {
            super::move_thread_modal::reduce_move_thread_action(state, action)
        }
        PostAction::EditHistoryLoaded { .. } | PostAction::VersionRestored { .. } => {
            super::edit_history::reduce_edit_history_action(state, action)
        }
        _ => Vec::new(),
    }
}

fn reduce_ack_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    if let PostAction::AcknowledgementCompleted {
        generation,
        request_id,
        post_id,
        user_id,
        result,
    } = action
    {
        return super::ack::handle_acknowledgement_completed(
            state,
            (generation, request_id),
            (post_id, user_id),
            result,
        );
    }
    Vec::new()
}

fn reduce_pin_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::SetPinnedSucceeded {
            generation,
            request_id,
            post_id,
        } => {
            if generation == state.workspace_generation {
                state.pin_requests.complete(&post_id, request_id);
            }
            Vec::new()
        }
        PostAction::SetPinnedFailed(generation, request_id, post_id, message) => {
            if let Some(previous_pinned) =
                state.apply_set_pinned_failed((generation, request_id), post_id, message)
            {
                return super::pinned_modal::handle_set_pinned_failed_in_modal(
                    state,
                    post_id,
                    previous_pinned,
                );
            }
            Vec::new()
        }
        PostAction::PinnedLoaded {
            generation,
            request_id,
            channel_id,
            posts,
            users,
        } => super::pinned_modal::handle_pinned_loaded(
            state,
            (generation, request_id),
            channel_id,
            &posts,
            users,
        ),
        PostAction::PinnedFailed(generation, request_id, channel_id, message) => {
            super::pinned_modal::handle_pinned_failed(
                state,
                (generation, request_id),
                channel_id,
                message,
            )
        }
        _ => Vec::new(),
    }
}

fn reduce_paged_posts_loaded(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    (posts, users): (PostList, Vec<User>),
    is_newer: bool,
) -> Vec<Effect> {
    let page = LoadedPostPage {
        channel_id,
        request_id,
        posts,
        users,
        is_around: false,
    };
    let mut effects = if is_newer {
        state.append_newer_posts(page);
        workspace::maybe_emit_read_receipt(state)
    } else {
        state.prepend_older_posts(page);
        Vec::new()
    };
    effects.extend(super::media::schedule_inline_image_loads(state));
    effects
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
    if sent.post.root_id.is_none() {
        state.threads_view.inbox.mark_followed(sent.post.id);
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
    effects.extend(super::media::schedule_inline_image_loads(state));
    effects
}

fn reduce_post_updated(state: &mut AppState, post: Post) -> Vec<Effect> {
    state.upsert_post(post);
    state.set_info(rust_i18n::t!("messages.edit_saved").into_owned());
    super::media::schedule_inline_image_loads(state)
}

fn reduce_post_deleted(state: &mut AppState, channel_id: Uuid, post_id: Uuid) -> Vec<Effect> {
    if state.is_channel_visible(channel_id) {
        state.remove_post_by_id(post_id);
    }
    state.set_info(rust_i18n::t!("messages.deleted").into_owned());
    Vec::new()
}

fn reduce_post_marked_unread(
    state: &AppState,
    generation: u64,
    subdomain: kerm_chat_api::Subdomain,
    team_id: Uuid,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain,
        team_id,
    })]
}

fn reduce_post_mark_unread_failed(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    prev_unread_divider_at: Option<u64>,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if state.active_channel_id == Some(channel_id) {
        state.unread_divider_at = prev_unread_divider_at;
        state.suppress_channel_read_receipt = false;
        state.stream.bump_revision();
    }
    state.set_error(message);
    state
        .active_server()
        .map(|server| {
            Effect::Query(QueryEffect::RefreshChannels {
                generation,
                subdomain: server.name.clone(),
                team_id: server.effective_team_id(),
            })
        })
        .into_iter()
        .collect()
}
