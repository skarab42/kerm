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
    },
    Failed {
        generation: u64,
        message: String,
    },
}

/// Reduces asynchronous scheduled-post query and mutation results.
pub(super) fn reduce_scheduled(state: &mut AppState, action: ScheduledAction) -> Vec<Effect> {
    match action {
        ScheduledAction::ListLoaded { generation, posts }
            if generation == state.workspace_generation =>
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
            let when = format_scheduled_timestamp(post.scheduled_at);
            state.scheduled.upsert(ScheduledPostEntry::from_api(*post));
            state.rebuild_sidebar();
            state.set_info(t!("scheduled.updated", when = when.as_str()).into_owned());
            Vec::new()
        }
        ScheduledAction::Deleted { generation, id } if generation == state.workspace_generation => {
            state.scheduled.remove(id);
            state.clamp_drafts_view_selection();
            state.rebuild_sidebar();
            state.set_info(t!("scheduled.deleted").into_owned());
            Vec::new()
        }
        ScheduledAction::SentNow {
            generation,
            scheduled_id,
            post,
        } => apply_scheduled_sent_now(state, generation, scheduled_id, *post),
        ScheduledAction::Failed {
            generation,
            message,
        } if generation == state.workspace_generation => {
            state.set_error(message);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_scheduled_sent_now(
    state: &mut AppState,
    generation: u64,
    scheduled_id: Uuid,
    post: Post,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.scheduled.remove(scheduled_id);
    state.clamp_drafts_view_selection();
    state.rebuild_sidebar();
    if state.active_channel_id == Some(post.channel_id) {
        state.upsert_post(post);
    }
    state.set_info(t!("scheduled.sent_now").into_owned());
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
