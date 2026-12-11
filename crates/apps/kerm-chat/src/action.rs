//! TEA actions, declarative effects, and top-level reducer dispatch.

mod commands;
mod composer_input;
mod input;
mod media;
mod messages_input;
mod mouse;
mod onboarding;
mod overlays;
mod reactions;
mod realtime;
mod status_cmd;
mod switcher;
#[cfg(test)]
mod tests;
mod thread;
mod thread_composer;
mod types;
mod workspace;

pub(crate) use self::types::{
    Action, DownloadAttachmentParams, Effect, MarkThreadReadParams, OlderPostsParams,
    PostLoadParams, ReactionParams, ThreadLoadParams, ThreadReplyParams, WorkspaceSnapshot,
};
use crate::state::{AppState, LoadedPostPage, MediaPreviewContent};

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => input::handle_key(state, key),
        Action::Mouse(mouse) => mouse::handle_mouse(state, mouse),
        Action::Paste(text) => input::handle_paste(state, &text),
        Action::WorkspaceLoaded {
            generation,
            snapshot,
        } => workspace::apply_workspace(state, generation, *snapshot),
        Action::PostSent(post) => {
            state.upsert_post(*post);
            workspace::maybe_emit_read_receipt(state)
        }
        Action::ChannelsRefreshed {
            generation,
            snapshot,
        } => workspace::apply_channels_refresh(state, generation, *snapshot),
        Action::StatusesRefreshed {
            generation,
            statuses,
        } => workspace::apply_statuses_refresh(state, generation, statuses),
        Action::StatusUpdated { generation, status } => {
            workspace::apply_status_updated(state, generation, status)
        }
        Action::CustomStatusUpdated { generation, status } => {
            workspace::apply_custom_status_updated(state, generation, status)
        }
        Action::MarkViewedFailed {
            channel_id,
            post_id,
        } => {
            state.rollback_read_receipt(channel_id, post_id);
            Vec::new()
        }
        Action::Realtime { generation, event } => {
            realtime::handle_realtime(state, generation, event)
        }
        Action::Tick => handle_tick(state),
        other => reduce_async_result(state, other),
    }
}

fn handle_tick(state: &mut AppState) -> Vec<Effect> {
    state.prune_expired_typing();
    if state.is_loading() || state.is_thread_loading() || state.needs_tick() {
        state.spinner_frame = state.spinner_frame.wrapping_add(1);
    }
    if let crate::state::Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Image {
            frames, frame_idx, ..
        } = &mut preview.content
        && frames.len() > 1
    {
        *frame_idx = (*frame_idx + 1) % frames.len();
    }
    Vec::new()
}

fn reduce_async_result(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ChannelPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
            reset_scroll,
        } => {
            state.apply_post_list(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll,
            });
            workspace::maybe_emit_read_receipt(state)
        }
        Action::OlderPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
        } => {
            state.prepend_older_posts(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll: false,
            });
            Vec::new()
        }
        Action::OlderPostsFailed {
            channel_id,
            request_id,
            message,
        } => workspace::handle_older_posts_failed(state, channel_id, request_id, message),
        other => reduce_error_result(state, other),
    }
}

fn reduce_error_result(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ThreadLoadFailed {
            generation,
            channel_id,
            root_post_id,
            request_id,
            is_older_page,
            message,
        } => reduce_thread_load_failed(
            state,
            thread::ThreadLoadFailure {
                generation,
                channel_id,
                root_post_id,
                request_id,
                is_older_page,
                message,
            },
        ),
        Action::AuthFailed {
            generation,
            reason,
            env_path_display,
        } => workspace::handle_auth_failed(state, generation, reason, env_path_display),
        Action::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        } => workspace::handle_api_error(state, generation, channel_id, request_id, message),
        other => reduce_post_mutation(state, other),
    }
}

fn reduce_thread_load_failed(
    state: &mut AppState,
    failure: thread::ThreadLoadFailure,
) -> Vec<Effect> {
    thread::handle_thread_load_failed(state, failure);
    Vec::new()
}

fn reduce_post_mutation(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ThreadLoaded(page) => return thread::handle_thread_loaded(state, *page),
        Action::ThreadReplySent { generation, post } => {
            return thread::handle_thread_reply_sent(state, generation, *post);
        }
        Action::PostUpdated(post) => {
            state.upsert_post(*post);
            state.set_info(rust_i18n::t!("messages.edit_saved").into_owned());
        }
        Action::PostDeleted {
            channel_id,
            post_id,
        } => {
            if state.active_channel_id == Some(channel_id) {
                state.remove_post_by_id(post_id);
            }
            state.set_info(rust_i18n::t!("messages.deleted").into_owned());
        }
        Action::ReactionAdded(reaction) => state.apply_reaction_added(&reaction),
        Action::ReactionRemoved {
            post_id,
            user_id,
            emoji_name,
        } => state.apply_reaction_removed(post_id, user_id, &emoji_name),
        Action::ClipboardImageRead { in_thread, result } => {
            return commands::handle_clipboard_image_read(state, in_thread, result);
        }
        Action::MediaNotice { is_error, message } => {
            if is_error {
                state.set_error(message);
            } else {
                state.set_info(message);
            }
        }
        Action::MediaPreviewLoaded {
            request_id,
            content,
        } => {
            if let crate::state::Overlay::MediaPreview(preview) = &mut state.overlay
                && preview.request_id == request_id
            {
                preview.content = content;
            }
        }
        _ => {}
    }
    Vec::new()
}
