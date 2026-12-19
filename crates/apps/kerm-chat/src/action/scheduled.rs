//! Scheduled-post TEA actions and asynchronous result reducer.

use kerm_chat_api::models::{post::Post, scheduled::ScheduledPost};
use kerm_chat_core::scheduled::ScheduledPostEntry;
use rust_i18n::t;
use uuid::Uuid;

use super::{Effect, drafts::clear_draft_and_emit};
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
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.updated", when = when.as_str()).into_owned());
}

fn apply_scheduled_deleted(state: &mut AppState, id: Uuid) {
    let _ = state.drafts_view.next_scheduled_request_id();
    state.scheduled.remove(id);
    state.clamp_drafts_view_selection();
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.deleted").into_owned());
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
    let channel_id = post.channel_id;
    let root_id = post.root_id;
    let when = format_scheduled_timestamp(post.scheduled_at);
    state.scheduled.upsert(ScheduledPostEntry::from_api(post));
    let effects = clear_originating_composer(state, source, channel_id, root_id);
    state.rebuild_sidebar();
    state.set_info(t!("scheduled.created", when = when.as_str()).into_owned());
    effects
}

fn clear_originating_composer(
    state: &mut AppState,
    source: Option<ScheduleSource>,
    channel_id: Uuid,
    root_id: Option<Uuid>,
) -> Vec<Effect> {
    match source {
        Some(ScheduleSource::ChannelComposer) => {
            if state.active_channel_id == Some(channel_id) {
                state.clear_composer();
                state.pending_attachments.clear();
            }
            clear_draft_and_emit(state, channel_id, None)
        }
        Some(ScheduleSource::ThreadComposer) => {
            if let Some(thread) = state.thread.as_deref_mut()
                && thread.session.channel_id == channel_id
                && Some(thread.session.root_post_id) == root_id
            {
                thread.session.pending_attachments.clear();
                state.clear_thread_composer();
            }
            clear_draft_and_emit(state, channel_id, root_id)
        }
        Some(ScheduleSource::SlashCommand) => {
            if state.active_channel_id == Some(channel_id) {
                state.pending_attachments.clear();
            }
            Vec::new()
        }
        None => Vec::new(),
    }
}
