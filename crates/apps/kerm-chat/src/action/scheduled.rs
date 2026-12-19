//! Scheduled-post TEA actions and asynchronous result reducer.

use kerm_chat_api::models::{post::Post, scheduled::ScheduledPost};
use kerm_chat_core::{drafts::DraftClearPolicy, scheduled::ScheduledPostEntry};
use rust_i18n::t;
use uuid::Uuid;

use super::{Effect, drafts::clear_sent_draft_if_unchanged};
use crate::{
    format::format_scheduled_timestamp,
    state::{AppState, ScheduleSource},
};

/// Scheduled-post query and mutation result actions.
#[derive(Debug)]
pub(crate) enum ScheduledAction {
    ListLoaded {
        generation: u64,
        request_id: u64,
        posts: Vec<ScheduledPost>,
    },
    Created {
        generation: u64,
        post: Box<ScheduledPost>,
        source: Option<ScheduleSource>,
    },
    Updated {
        generation: u64,
        post: Box<ScheduledPost>,
    },
    Deleted {
        generation: u64,
        id: Uuid,
    },
    SentNow {
        generation: u64,
        scheduled_id: Uuid,
        post: Box<Post>,
        delete_failed: bool,
    },
    Failed {
        generation: u64,
        send_now_id: Option<Uuid>,
        message: String,
    },
}

/// Reduces asynchronous scheduled-post query and mutation results.
pub(super) fn reduce_scheduled(state: &mut AppState, action: ScheduledAction) -> Vec<Effect> {
    match action {
        ScheduledAction::ListLoaded {
            generation,
            request_id,
            posts,
        } if generation == state.workspace_generation
            && request_id == state.drafts_view.scheduled_request_id =>
        {
            state.scheduled.set_from_api(posts);
            reconcile_editing_scheduled(state);
            state.clamp_drafts_view_selection();
            state.rebuild_sidebar();
            Vec::new()
        }
        ScheduledAction::Created {
            generation,
            post,
            source,
        } => apply_scheduled_created(state, generation, *post, source),
        ScheduledAction::Updated { generation, post }
            if generation == state.workspace_generation =>
        {
            apply_scheduled_updated(state, *post);
            Vec::new()
        }
        ScheduledAction::Deleted { generation, id } if generation == state.workspace_generation => {
            apply_scheduled_deleted(state, id);
            Vec::new()
        }
        ScheduledAction::SentNow {
            generation,
            scheduled_id,
            post,
            delete_failed,
        } => apply_scheduled_sent_now(state, generation, scheduled_id, *post, delete_failed),
        ScheduledAction::Failed {
            generation,
            send_now_id,
            message,
        } if generation == state.workspace_generation => {
            if let Some(id) = send_now_id {
                state.drafts_view.in_flight_send_now.remove(&id);
            }
            state.set_error(message);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_scheduled_updated(state: &mut AppState, post: ScheduledPost) {
    let _ = state.drafts_view.next_scheduled_request_id();
    let when = format_scheduled_timestamp(post.scheduled_at);
    state.scheduled.upsert(ScheduledPostEntry::from_api(post));
    reconcile_editing_scheduled(state);
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.updated", when = when.as_str()).into_owned());
}

fn apply_scheduled_deleted(state: &mut AppState, id: Uuid) {
    let _ = state.drafts_view.next_scheduled_request_id();
    state.scheduled.remove(id);
    reconcile_editing_scheduled(state);
    state.clamp_drafts_view_selection();
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.deleted").into_owned());
}

fn reconcile_editing_scheduled(state: &mut AppState) {
    let Some((id, in_thread)) = state
        .editing_scheduled
        .as_ref()
        .map(|e| (e.id, e.root_id.is_some()))
    else {
        return;
    };
    if let Some(latest) = state.scheduled.get(id).cloned() {
        state.editing_scheduled = Some(latest);
    } else {
        state.exit_edit_mode(in_thread);
    }
}

fn apply_scheduled_sent_now(
    state: &mut AppState,
    generation: u64,
    scheduled_id: Uuid,
    post: Post,
    delete_failed: bool,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.drafts_view.in_flight_send_now.remove(&scheduled_id);
    let _ = state.drafts_view.next_scheduled_request_id();
    if state.active_channel_id == Some(post.channel_id) {
        state.upsert_post(post);
    }
    if delete_failed {
        state.set_error(t!("scheduled.sent_now_delete_failed").into_owned());
    } else {
        state.scheduled.remove(scheduled_id);
        reconcile_editing_scheduled(state);
        state.clamp_drafts_view_selection();
        state.rebuild_sidebar();
        state.set_info(t!("scheduled.sent_now").into_owned());
    }
    Vec::new()
}

fn apply_scheduled_created(
    state: &mut AppState,
    generation: u64,
    post: ScheduledPost,
    source: Option<ScheduleSource>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let _ = state.drafts_view.next_scheduled_request_id();
    let (channel_id, root_id) = (post.channel_id, post.root_id);
    let submitted_msg = post.message.clone();
    let submitted_files = post.file_ids.len();
    let when = format_scheduled_timestamp(post.scheduled_at);
    state.scheduled.upsert(ScheduledPostEntry::from_api(post));
    let effects = clear_originating_composer(
        state,
        source,
        (channel_id, root_id),
        (&submitted_msg, submitted_files),
    );
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.created", when = when.as_str()).into_owned());
    effects
}

fn clear_originating_composer(
    state: &mut AppState,
    source: Option<ScheduleSource>,
    (channel_id, root_id): (Uuid, Option<Uuid>),
    (submitted_msg, submitted_files): (&str, usize),
) -> Vec<Effect> {
    let policy = DraftClearPolicy::IfUnchanged(None);
    match source {
        Some(ScheduleSource::ChannelComposer) => {
            if state.active_channel_id == Some(channel_id) && !state.is_editing_in(false) {
                if state.composer.lines().join("\n").trim() == submitted_msg.trim() {
                    state.clear_composer();
                }
                if state.pending_attachments.len() == submitted_files {
                    state.pending_attachments.clear();
                }
            }
            clear_sent_draft_if_unchanged(state, channel_id, None, &policy, submitted_msg)
        }
        Some(ScheduleSource::ThreadComposer) => {
            if !state.is_editing_in(true) {
                let clear_text = state
                    .thread
                    .as_deref_mut()
                    .filter(|t| {
                        t.session.channel_id == channel_id
                            && Some(t.session.root_post_id) == root_id
                    })
                    .is_some_and(|t| {
                        if t.session.pending_attachments.len() == submitted_files {
                            t.session.pending_attachments.clear();
                        }
                        t.composer.lines().join("\n").trim() == submitted_msg.trim()
                    });
                if clear_text {
                    state.clear_thread_composer();
                }
            }
            clear_sent_draft_if_unchanged(state, channel_id, root_id, &policy, submitted_msg)
        }
        Some(ScheduleSource::SlashCommand) => {
            clear_slash_scheduled_attachments(state, channel_id, root_id, submitted_files);
            Vec::new()
        }
        None => Vec::new(),
    }
}

fn clear_slash_scheduled_attachments(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    submitted_files: usize,
) {
    if root_id.is_some() {
        if !state.is_editing_in(true)
            && let Some(thread) = state.thread.as_deref_mut().filter(|t| {
                t.session.channel_id == channel_id && Some(t.session.root_post_id) == root_id
            })
            && thread.session.pending_attachments.len() == submitted_files
        {
            thread.session.pending_attachments.clear();
        }
    } else if state.active_channel_id == Some(channel_id)
        && !state.is_editing_in(false)
        && state.pending_attachments.len() == submitted_files
    {
        state.pending_attachments.clear();
    }
}
