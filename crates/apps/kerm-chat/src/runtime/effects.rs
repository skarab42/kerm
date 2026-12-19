//! Exhaustive TEA effect dispatcher routing each [`Effect`] to its async task or session handler.

use std::collections::HashSet;

use kerm_chat_rt::RealtimeCommand;
use kerm_tui::{TerminalSession, apply_window_title, dispatch_notification};
use uuid::Uuid;

use super::{
    RuntimeContext,
    api_tasks::{
        RefreshChannelsParams, spawn_load_post_for_jump, spawn_load_posts, spawn_mark_viewed,
        spawn_paged_posts_query, spawn_refresh_channels, spawn_refresh_statuses,
        spawn_send_message,
    },
    config_effects::{
        handle_create_keymap, handle_edit_keymap, handle_reload_config,
        handle_save_collapsed_sections, handle_save_command_history, handle_save_keymap,
        handle_save_notifications, handle_save_theme, handle_save_update_check,
        handle_set_mouse_capture, handle_theme_file, handle_update_keymap,
        save_workspace_preference,
    },
    dm_tasks::spawn_dm_effect,
    draft_tasks::DraftWrite,
    media_tasks::spawn_load_media_preview,
    meet_tasks::spawn_meet_effect,
    mutation_tasks::{
        spawn_add_reaction, spawn_clear_custom_status, spawn_delete_post, spawn_edit_post,
        spawn_remove_reaction, spawn_set_custom_status, spawn_update_category_mute,
        spawn_update_channel_notify_props, spawn_update_status,
    },
    scheduled_tasks::{load_scheduled_posts_action, spawn_scheduled_post_effect},
    search_tasks::{spawn_search_effect, spawn_set_post_flagged},
    session_effects::{
        handle_connect_effect, handle_logout_effect, handle_switch_workspace, send_realtime_cmd,
        start_realtime_session, stop_realtime_session, wake_realtime_session,
    },
    thread_tasks::{spawn_load_thread, spawn_load_threads_list, spawn_thread_post_effect},
    transfer_tasks::{
        spawn_copy_to_clipboard, spawn_download_attachment, spawn_open_url,
        spawn_read_clipboard_image, spawn_send_message_with_attachments,
    },
};
use crate::{
    action::{Effect, MediaEffect, PostEffect, QueryEffect, SessionEffect, StatusEffect},
    state::AppState,
};

pub(super) fn dispatch_effects(
    mut session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    state: &AppState,
    effects: Vec<Effect>,
) {
    if effects.is_empty() {
        return;
    }
    let needs_users = effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Query(
                QueryEffect::LoadChannelPosts(_)
                    | QueryEffect::LoadOlderPosts(_)
                    | QueryEffect::LoadNewerPosts(_)
                    | QueryEffect::LoadPostThread(_)
                    | QueryEffect::LoadThreadsList(_)
                    | QueryEffect::RefreshChannels { .. }
                    | QueryEffect::SearchPosts(_)
                    | QueryEffect::LoadFlaggedPosts(_)
            )
        )
    });
    let me_id = state.me.as_ref().map(|m| m.id);
    let known_users: HashSet<Uuid> = if needs_users {
        state.users.keys().copied().chain(me_id).collect()
    } else {
        HashSet::new()
    };
    for effect in effects {
        dispatch_one_effect(session.as_deref_mut(), ctx, effect, me_id, &known_users);
    }
}

fn dispatch_one_effect(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    effect: Effect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::Session(effect) => dispatch_session_effect(session, ctx, effect),
        Effect::Query(effect) => dispatch_query_effect(ctx, effect, me_id, known_users),
        Effect::Post(effect) => dispatch_post_effect(ctx, effect),
        Effect::Status(effect) => dispatch_status_effect(ctx, effect),
        Effect::Media(effect) => dispatch_media_effect(ctx, effect),
        Effect::Meet(effect) => spawn_meet_effect(ctx, effect),
    }
}

fn dispatch_session_effect(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    effect: SessionEffect,
) {
    match effect {
        SessionEffect::ConnectWithToken {
            token,
            save_backend,
            generation,
        } => handle_connect_effect(ctx, token, save_backend, generation),
        SessionEffect::StartRealtime {
            generation,
            subscription,
        } => start_realtime_session(ctx, generation, subscription),
        SessionEffect::StopRealtime => stop_realtime_session(ctx),
        SessionEffect::WakeRealtime => wake_realtime_session(ctx),
        SessionEffect::Logout { generation } => handle_logout_effect(ctx, generation),
        SessionEffect::WatchChannel {
            subdomain,
            channel_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::WatchChannel {
                subdomain,
                channel_id,
            },
        ),
        SessionEffect::SendTyping {
            channel_id,
            user_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::SendTyping {
                channel_id,
                user_id,
            },
        ),
        SessionEffect::SwitchWorkspace {
            subdomain,
            request_id,
        } => handle_switch_workspace(ctx, subdomain, request_id),
        other => dispatch_preference_or_notify_effect(session, ctx, other),
    }
}

fn dispatch_preference_or_notify_effect(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    effect: SessionEffect,
) {
    match effect {
        SessionEffect::SaveWorkspacePreference(subdomain) => {
            save_workspace_preference(ctx, &subdomain);
        }
        SessionEffect::SaveTheme(name) => handle_save_theme(ctx, name),
        SessionEffect::CreateTheme { name, source } => handle_theme_file(ctx, name, Some(source)),
        SessionEffect::EditTheme { name } => handle_theme_file(ctx, name, None),
        SessionEffect::ReloadThemes => handle_reload_config(ctx, true),
        SessionEffect::SaveKeymap(name) => handle_save_keymap(ctx, name),
        SessionEffect::CreateKeymap {
            name,
            base,
            source_overrides,
        } => handle_create_keymap(ctx, name, base, source_overrides),
        SessionEffect::EditKeymap { name } => handle_edit_keymap(ctx, name),
        SessionEffect::UpdateKeymap { name } => handle_update_keymap(ctx, name),
        SessionEffect::ReloadKeymaps => handle_reload_config(ctx, false),
        SessionEffect::SetMouseCapture(enabled) => {
            handle_set_mouse_capture(session, ctx, enabled);
        }
        SessionEffect::SaveCommandHistory(commands) => handle_save_command_history(ctx, &commands),
        SessionEffect::SaveCollapsedSections(sections) => {
            handle_save_collapsed_sections(ctx, sections);
        }
        SessionEffect::SaveNotifications(notifications) => {
            handle_save_notifications(ctx, notifications);
        }
        SessionEffect::SaveUpdateCheck(_)
        | SessionEffect::CheckForUpdate
        | SessionEffect::InstallUpdate(_)
        | SessionEffect::Notify { .. }
        | SessionEffect::SetWindowTitle(_) => dispatch_update_or_notify_effect(ctx, effect),
        SessionEffect::Redraw
        | SessionEffect::ConnectWithToken { .. }
        | SessionEffect::StartRealtime { .. }
        | SessionEffect::StopRealtime
        | SessionEffect::WakeRealtime
        | SessionEffect::Logout { .. }
        | SessionEffect::WatchChannel { .. }
        | SessionEffect::SendTyping { .. }
        | SessionEffect::SwitchWorkspace { .. } => {}
    }
}

fn dispatch_update_or_notify_effect(ctx: &mut RuntimeContext, effect: SessionEffect) {
    let path = kerm_tui::UiConfigStore::kerm_paths(&ctx.store).update_state_path();
    let app = ("kerm-chat", env!("CARGO_PKG_VERSION"));
    let wrap = |ev| crate::action::Action::Workspace(crate::action::WorkspaceAction::Update(ev));
    match effect {
        SessionEffect::SaveUpdateCheck(freq) => handle_save_update_check(ctx, freq),
        SessionEffect::CheckForUpdate => {
            kerm_core::update::spawn_manual_update_check(app, path, ctx.tx.clone(), wrap);
        }
        SessionEffect::InstallUpdate(release) => {
            kerm_core::update::spawn_install_update(app, path, release, ctx.tx.clone(), wrap);
        }
        SessionEffect::Notify {
            title,
            body,
            desktop,
            bell,
        } => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            dispatch_notification(ctx.notify_caps, &title, &body, desktop, bell);
        }
        SessionEffect::SetWindowTitle(title) => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            apply_window_title(&title);
        }
        _ => {}
    }
}

fn dispatch_query_effect(
    ctx: &RuntimeContext,
    effect: QueryEffect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        QueryEffect::LoadChannelPosts(params) => spawn_load_posts(ctx, params, known_users),
        other @ (QueryEffect::LoadOlderPosts(_) | QueryEffect::LoadNewerPosts(_)) => {
            spawn_paged_posts_query(ctx, other, known_users);
        }
        QueryEffect::LoadPostThread(params) => spawn_load_thread(ctx, params, known_users),
        QueryEffect::LoadPostForJump {
            generation,
            subdomain,
            post_id,
        } => spawn_load_post_for_jump(ctx, generation, subdomain, post_id),
        QueryEffect::LoadThreadsList(params) => spawn_load_threads_list(ctx, params, known_users),
        QueryEffect::LoadScheduledPosts {
            generation,
            subdomain,
            team_id,
        } => ctx.spawn_api_action(move |api, _| async move {
            load_scheduled_posts_action(&api, generation, subdomain, team_id).await
        }),
        QueryEffect::RefreshChannels {
            generation,
            subdomain,
            team_id,
        } => {
            let params = RefreshChannelsParams {
                generation,
                subdomain,
                team_id,
                me_id,
            };
            spawn_refresh_channels(ctx, params, known_users);
        }
        QueryEffect::RefreshStatuses {
            generation,
            subdomain,
            user_ids,
        } => spawn_refresh_statuses(ctx, generation, subdomain, user_ids),
        other @ (QueryEffect::SearchPosts(_) | QueryEffect::LoadFlaggedPosts(_)) => {
            spawn_search_effect(ctx, other, known_users);
        }
        other @ (QueryEffect::ListTeamUsers { .. }
        | QueryEffect::SearchUsers(_)
        | QueryEffect::CreateDirectChannel(_)) => spawn_dm_effect(ctx, other),
    }
}

fn dispatch_post_effect(ctx: &mut RuntimeContext, effect: PostEffect) {
    match effect {
        PostEffect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
            draft_policy,
        } => spawn_send_message(
            ctx,
            (generation, subdomain, channel_id),
            message,
            draft_policy,
        ),
        PostEffect::SendMessageWithAttachments(params) => {
            spawn_send_message_with_attachments(ctx, params);
        }
        other @ (PostEffect::SendThreadReply(_)
        | PostEffect::MarkThreadRead(_)
        | PostEffect::MarkAllThreadsRead { .. }
        | PostEffect::MarkThreadUnread(_)
        | PostEffect::SetThreadFollowing(_)) => spawn_thread_post_effect(ctx, other),
        PostEffect::EditPost {
            generation,
            subdomain,
            post_id,
            message,
        } => spawn_edit_post(ctx, generation, subdomain, post_id, message),
        PostEffect::DeletePost {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_delete_post(ctx, generation, subdomain, channel_id, post_id),
        PostEffect::AddReaction(params) => spawn_add_reaction(ctx, params),
        PostEffect::RemoveReaction(params) => spawn_remove_reaction(ctx, params),
        PostEffect::MarkChannelViewed {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, generation, subdomain, channel_id, post_id),
        PostEffect::UpdateChannelNotifyProps(params) => {
            spawn_update_channel_notify_props(ctx, params);
        }
        PostEffect::UpdateCategoryMute(params) => spawn_update_category_mute(ctx, params),
        PostEffect::UpsertDraft(params) => ctx.spawn_draft_task(DraftWrite::Save(params)),
        PostEffect::DeleteDraft(params) => ctx.spawn_draft_task(DraftWrite::Delete(params)),
        PostEffect::SetPostFlagged(params) => spawn_set_post_flagged(ctx, params),
        other => spawn_scheduled_post_effect(ctx, other),
    }
}

fn dispatch_status_effect(ctx: &RuntimeContext, effect: StatusEffect) {
    match effect {
        StatusEffect::Update {
            generation,
            subdomain,
            user_id,
            status,
        } => spawn_update_status(ctx, generation, subdomain, user_id, status),
        StatusEffect::SetCustom {
            generation,
            subdomain,
            status,
        } => spawn_set_custom_status(ctx, generation, subdomain, status),
        StatusEffect::ClearCustom {
            generation,
            subdomain,
        } => spawn_clear_custom_status(ctx, generation, subdomain),
    }
}

fn dispatch_media_effect(ctx: &RuntimeContext, effect: MediaEffect) {
    match effect {
        MediaEffect::ReadClipboardImage(target) => spawn_read_clipboard_image(ctx, target),
        MediaEffect::CopyToClipboard(text) => spawn_copy_to_clipboard(ctx, text),
        MediaEffect::DownloadAttachment(params) => spawn_download_attachment(ctx, params),
        MediaEffect::OpenUrl(url) => spawn_open_url(ctx, url),
        MediaEffect::LoadPreview {
            generation,
            request_id,
            subdomain,
            source,
        } => spawn_load_media_preview(ctx, generation, request_id, subdomain, source),
    }
}
