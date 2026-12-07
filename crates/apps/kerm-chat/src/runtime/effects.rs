//! TEA effect dispatcher and Pusher real-time session lifecycle helpers.

use std::collections::HashSet;

use kerm_chat_api::{Subdomain, models::user::PresenceState};
use kerm_chat_rt::{PusherConfig, RealtimeCommand, WorkspaceSubscription, run_session};
use kerm_tui::ThemePreset;
use tokio::sync::mpsc;
use tracing::warn;
use uuid::Uuid;

use super::{
    REALTIME_CHANNEL_CAPACITY, RealtimeHandle, RuntimeContext,
    api_tasks::{
        DownloadAttachmentParams, OlderPostsParams, PostLoadParams, RefreshChannelsParams,
        handle_connect_effect, spawn_download_attachment, spawn_load_older_posts, spawn_load_posts,
        spawn_mark_viewed, spawn_open_url, spawn_read_clipboard_image, spawn_refresh_channels,
        spawn_refresh_statuses, spawn_send_message, spawn_send_message_with_attachments,
    },
    load_error_to_action,
    media_tasks::spawn_load_media_preview,
    spawn_workspace_load,
    thread_tasks::dispatch_thread_effect,
};
use crate::{
    action::{Action, Effect},
    loader::{
        SendAttachmentsParams, add_reaction, clear_my_custom_status, delete_post, edit_post,
        remove_reaction, set_my_custom_status, update_my_status,
    },
    state::AppState,
};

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
        } => {
            handle_connect_effect(ctx, token, save_token, generation);
        }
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
        Effect::UpdateStatus { .. }
        | Effect::SetCustomStatus { .. }
        | Effect::ClearCustomStatus { .. } => dispatch_status_effect(ctx, effect),
        other => dispatch_api_effect(ctx, other, me_id, known_users),
    }
}

fn dispatch_status_effect(ctx: &RuntimeContext, effect: Effect) {
    match effect {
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
        _ => {}
    }
}

fn spawn_update_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_id: Uuid,
    status: PresenceState,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match update_my_status(&api, &subdomain, user_id, status).await {
            Ok(updated) => Action::StatusUpdated {
                generation,
                status: updated,
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_set_custom_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    status: kerm_chat_api::models::user::CustomStatus,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match set_my_custom_status(&api, &subdomain, &status).await {
            Ok(()) => Action::CustomStatusUpdated {
                generation,
                status: Some(status),
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_clear_custom_status(ctx: &RuntimeContext, generation: u64, subdomain: Subdomain) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match clear_my_custom_status(&api, &subdomain).await {
            Ok(()) => Action::CustomStatusUpdated {
                generation,
                status: None,
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        let _ = tx.send(action).await;
    });
}

fn handle_save_command_history(ctx: &RuntimeContext, commands: &[String]) {
    if let Err(err) = ctx.store.save_command_history(commands) {
        warn!("failed to persist command history: {err}");
    }
}

fn handle_save_collapsed_sections(ctx: &mut RuntimeContext, sections: Vec<String>) {
    ctx.user_config.collapsed_sections = sections;
    if let Err(err) = ctx.store.save_config(&ctx.user_config) {
        warn!(error = %err, "failed to persist collapsed sidebar sections to config.toml");
    }
}

fn spawn_edit_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    post_id: Uuid,
    message: String,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match edit_post(&api, &subdomain, post_id, message).await {
            Ok(post) => Action::PostUpdated(Box::new(post)),
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_delete_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match delete_post(&api, &subdomain, post_id).await {
            Ok(()) => Action::PostDeleted {
                channel_id,
                post_id,
            },
            Err(err) => load_error_to_action(err, env_display, generation, Some(channel_id), None),
        };
        let _ = tx.send(action).await;
    });
}

fn dispatch_api_effect(
    ctx: &RuntimeContext,
    effect: Effect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::LoadChannelPosts { .. } | Effect::LoadOlderPosts { .. } => {
            dispatch_post_effect(ctx, effect, known_users);
        }
        Effect::LoadPostThread { .. }
        | Effect::SendThreadReply { .. }
        | Effect::MarkThreadRead { .. } => dispatch_thread_effect(ctx, effect, known_users),
        Effect::EditPost { .. }
        | Effect::DeletePost { .. }
        | Effect::AddReaction { .. }
        | Effect::RemoveReaction { .. } => dispatch_post_mutation_effect(ctx, effect),
        Effect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
        } => spawn_send_message(ctx, generation, subdomain, channel_id, message),
        Effect::SendMessageWithAttachments { .. }
        | Effect::ReadClipboardImage { .. }
        | Effect::DownloadAttachment { .. }
        | Effect::OpenUrl(_)
        | Effect::LoadMediaPreview { .. } => {
            dispatch_attachment_effect(ctx, effect);
        }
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
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, subdomain, channel_id, post_id),
        _ => {}
    }
}

fn dispatch_attachment_effect(ctx: &RuntimeContext, effect: Effect) {
    match effect {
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
            request_id,
            subdomain,
            source,
        } => spawn_load_media_preview(ctx, request_id, subdomain, source),
        _ => {}
    }
}

fn dispatch_post_mutation_effect(ctx: &RuntimeContext, effect: Effect) {
    match effect {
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
        other => dispatch_reaction_effect(ctx, other),
    }
}

fn dispatch_reaction_effect(ctx: &RuntimeContext, effect: Effect) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    match effect {
        Effect::AddReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        } => {
            tokio::spawn(async move {
                let action =
                    match add_reaction(&api, &subdomain, user_id, post_id, emoji_name).await {
                        Ok(reaction) => Action::ReactionAdded(reaction),
                        Err(err) => load_error_to_action(err, env_display, generation, None, None),
                    };
                let _ = tx.send(action).await;
            });
        }
        Effect::RemoveReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        } => {
            tokio::spawn(async move {
                let action = match remove_reaction(&api, &subdomain, post_id, &emoji_name).await {
                    Ok(()) => Action::ReactionRemoved {
                        post_id,
                        user_id,
                        emoji_name,
                    },
                    Err(err) => load_error_to_action(err, env_display, generation, None, None),
                };
                let _ = tx.send(action).await;
            });
        }
        _ => {}
    }
}

fn dispatch_post_effect(ctx: &RuntimeContext, effect: Effect, known_users: &HashSet<Uuid>) {
    match effect {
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
            subdomain,
            channel_id,
            before,
            request_id,
        } => spawn_load_older_posts(
            ctx,
            OlderPostsParams {
                subdomain,
                channel_id,
                before,
                request_id,
            },
            known_users,
        ),
        _ => {}
    }
}

fn handle_switch_workspace(ctx: &mut RuntimeContext, subdomain: &Subdomain, generation: u64) {
    stop_realtime_session(ctx);
    ctx.reset_in_flight_guards();
    ctx.user_config.workspace = Some(subdomain.as_str().to_owned());
    if let Err(err) = ctx.store.save_config(&ctx.user_config) {
        warn!(error = %err, "failed to persist workspace switch to config.toml");
    }
    let Some(api) = ctx.api.clone() else {
        return;
    };
    spawn_workspace_load(
        api,
        ctx.user_config.workspace.clone(),
        ctx.store.env_path().display().to_string(),
        generation,
        ctx.tx.clone(),
    );
}

fn handle_save_theme(ctx: &mut RuntimeContext, preset: ThemePreset) {
    ctx.user_config.theme = preset;
    if let Err(err) = ctx.store.save_config(&ctx.user_config) {
        warn!(error = %err, "failed to persist theme change to config.toml");
    }
}

fn start_realtime_session(ctx: &mut RuntimeContext, generation: u64, sub: WorkspaceSubscription) {
    stop_realtime_session(ctx);
    let Some(api) = ctx.api.clone() else {
        return;
    };

    let tx_actions = ctx.tx.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    let (rt_tx, mut rt_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    ctx.realtime_cmd_tx = Some(cmd_tx);

    let config = PusherConfig::new(vec![sub]);
    let session = tokio::spawn(async move {
        run_session(&api, &config, &rt_tx, &mut cmd_rx).await;
    });
    let forwarder = tokio::spawn(async move {
        while let Some(event) = rt_rx.recv().await {
            if tx_actions
                .send(Action::Realtime { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    });
    ctx.realtime = Some(RealtimeHandle { session, forwarder });
}

fn stop_realtime_session(ctx: &mut RuntimeContext) {
    ctx.realtime = None;
    ctx.realtime_cmd_tx = None;
}

fn send_realtime_cmd(ctx: &RuntimeContext, cmd: RealtimeCommand) {
    if let Some(cmd_tx) = &ctx.realtime_cmd_tx
        && let Err(err) = cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue realtime command");
    }
}
