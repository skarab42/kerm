//! Exhaustive TEA effect dispatcher routing each [`Effect`] to its async task or session handler.

use std::collections::HashSet;

use kerm_chat_rt::RealtimeCommand;
use uuid::Uuid;

use super::{
    RuntimeContext,
    api_tasks::{
        OlderPostsParams, PostLoadParams, RefreshChannelsParams, spawn_load_older_posts,
        spawn_load_posts, spawn_mark_viewed, spawn_refresh_channels, spawn_refresh_statuses,
        spawn_send_message,
    },
    media_tasks::spawn_load_media_preview,
    mutation_tasks::{
        ReactionParams, spawn_add_reaction, spawn_clear_custom_status, spawn_delete_post,
        spawn_edit_post, spawn_remove_reaction, spawn_set_custom_status, spawn_update_status,
    },
    session_effects::{
        handle_connect_effect, handle_save_collapsed_sections, handle_save_command_history,
        handle_save_theme, handle_switch_workspace, send_realtime_cmd, start_realtime_session,
        stop_realtime_session,
    },
    thread_tasks::{
        ThreadLoadParams, ThreadReplyParams, spawn_load_thread, spawn_mark_thread_read,
        spawn_send_thread_reply,
    },
    transfer_tasks::{
        DownloadAttachmentParams, spawn_download_attachment, spawn_open_url,
        spawn_read_clipboard_image, spawn_send_message_with_attachments,
    },
};
use crate::{action::Effect, loader::SendAttachmentsParams, state::AppState};

pub(super) fn dispatch_effects(ctx: &mut RuntimeContext, state: &AppState, effects: Vec<Effect>) {
    if effects.is_empty() {
        return;
    }
    let needs_users = effects.iter().any(|e| {
        matches!(
            e,
            Effect::LoadChannelPosts { .. }
                | Effect::LoadOlderPosts { .. }
                | Effect::LoadPostThread { .. }
                | Effect::RefreshChannels { .. }
        )
    });
    let known_users: HashSet<Uuid> = if needs_users {
        state.users.keys().copied().collect()
    } else {
        HashSet::new()
    };
    let me_id = state.me.as_ref().map(|m| m.id);
    for effect in effects {
        dispatch_one_effect(ctx, effect, me_id, &known_users);
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "single exhaustive match on Effect guarantees compile-time coverage of every variant"
)]
fn dispatch_one_effect(
    ctx: &mut RuntimeContext,
    effect: Effect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::ConnectWithToken {
            token,
            save_token,
            generation,
        } => handle_connect_effect(ctx, token, save_token, generation),
        Effect::StartRealtime {
            generation,
            subscription,
        } => start_realtime_session(ctx, generation, subscription),
        Effect::StopRealtime => stop_realtime_session(ctx),
        Effect::WatchChannel {
            subdomain,
            channel_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::WatchChannel {
                subdomain,
                channel_id,
            },
        ),
        Effect::SendTyping {
            channel_id,
            user_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::SendTyping {
                channel_id,
                user_id,
            },
        ),
        Effect::SwitchWorkspace {
            subdomain,
            generation,
        } => handle_switch_workspace(ctx, &subdomain, generation),
        Effect::SaveTheme(preset) => handle_save_theme(ctx, preset),
        Effect::SaveCommandHistory(commands) => handle_save_command_history(ctx, &commands),
        Effect::SaveCollapsedSections(sections) => handle_save_collapsed_sections(ctx, sections),
        Effect::UpdateStatus {
            generation,
            subdomain,
            user_id,
            status,
        } => spawn_update_status(ctx, generation, subdomain, user_id, status),
        Effect::SetCustomStatus {
            generation,
            subdomain,
            status,
        } => spawn_set_custom_status(ctx, generation, subdomain, status),
        Effect::ClearCustomStatus {
            generation,
            subdomain,
        } => spawn_clear_custom_status(ctx, generation, subdomain),
        Effect::LoadChannelPosts {
            generation,
            subdomain,
            channel_id,
            request_id,
            reset_scroll,
        } => spawn_load_posts(
            ctx,
            PostLoadParams {
                generation,
                subdomain,
                channel_id,
                request_id,
                reset_scroll,
            },
            known_users,
        ),
        Effect::LoadOlderPosts {
            generation,
            subdomain,
            channel_id,
            before,
            request_id,
        } => spawn_load_older_posts(
            ctx,
            OlderPostsParams {
                generation,
                subdomain,
                channel_id,
                before,
                request_id,
            },
            known_users,
        ),
        Effect::LoadPostThread {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post,
            request_id,
        } => spawn_load_thread(
            ctx,
            ThreadLoadParams {
                generation,
                subdomain,
                channel_id,
                root_post_id,
                from_post,
                request_id,
            },
            known_users,
        ),
        Effect::SendThreadReply {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            message,
        } => spawn_send_thread_reply(
            ctx,
            ThreadReplyParams {
                generation,
                subdomain,
                channel_id,
                root_post_id,
                message,
            },
        ),
        Effect::MarkThreadRead {
            subdomain,
            team_id,
            thread_id,
            timestamp_ms,
        } => spawn_mark_thread_read(ctx, subdomain, team_id, thread_id, timestamp_ms),
        Effect::EditPost {
            generation,
            subdomain,
            post_id,
            message,
        } => spawn_edit_post(ctx, generation, subdomain, post_id, message),
        Effect::DeletePost {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_delete_post(ctx, generation, subdomain, channel_id, post_id),
        Effect::AddReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        } => spawn_add_reaction(
            ctx,
            ReactionParams {
                generation,
                subdomain,
                user_id,
                post_id,
                emoji_name,
            },
        ),
        Effect::RemoveReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        } => spawn_remove_reaction(
            ctx,
            ReactionParams {
                generation,
                subdomain,
                user_id,
                post_id,
                emoji_name,
            },
        ),
        Effect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
        } => spawn_send_message(ctx, generation, subdomain, channel_id, message),
        Effect::SendMessageWithAttachments {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            message,
            attachments,
        } => spawn_send_message_with_attachments(
            ctx,
            SendAttachmentsParams {
                generation,
                subdomain,
                channel_id,
                root_post_id,
                message,
                attachments,
            },
        ),
        Effect::ReadClipboardImage { in_thread } => spawn_read_clipboard_image(ctx, in_thread),
        Effect::DownloadAttachment {
            generation,
            subdomain,
            file_id,
            filename,
            open_after,
        } => spawn_download_attachment(
            ctx,
            DownloadAttachmentParams {
                generation,
                subdomain,
                file_id,
                filename,
                open_after,
            },
        ),
        Effect::OpenUrl(url) => spawn_open_url(ctx, url),
        Effect::LoadMediaPreview {
            generation,
            request_id,
            subdomain,
            source,
        } => spawn_load_media_preview(ctx, generation, request_id, subdomain, source),
        Effect::RefreshChannels {
            generation,
            subdomain,
            team_id,
        } => spawn_refresh_channels(
            ctx,
            RefreshChannelsParams {
                generation,
                subdomain,
                team_id,
                me_id,
            },
            known_users,
        ),
        Effect::RefreshStatuses {
            generation,
            subdomain,
            user_ids,
        } => spawn_refresh_statuses(ctx, generation, subdomain, user_ids),
        Effect::MarkChannelViewed {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, generation, subdomain, channel_id, post_id),
    }
}
