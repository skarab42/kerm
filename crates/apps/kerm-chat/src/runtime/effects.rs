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
    meet_tasks::spawn_meet_effect,
    mutation_tasks::{
        dispatch_status_effect, spawn_add_reaction, spawn_delete_post, spawn_edit_post,
        spawn_execute_command, spawn_remove_reaction, spawn_update_category_mute,
        spawn_update_channel_notify_props,
    },
    reminder_tasks::{ReminderTask, spawn_reminder_task},
    scheduled_tasks::{
        ScheduledPostEffect, spawn_load_scheduled_posts, spawn_scheduled_post_effect,
    },
    search_tasks::{spawn_search_effect, spawn_set_post_flagged},
    session_effects::{
        handle_connect_effect, handle_logout_effect, handle_switch_workspace, send_realtime_cmd,
        start_realtime_session, stop_realtime_session, wake_realtime_session,
    },
    thread_tasks::{spawn_thread_post_effect, spawn_thread_query},
    transfer_tasks::{dispatch_media_effect, spawn_send_message_with_attachments},
};
use crate::{
    action::{Effect, PostEffect, QueryEffect, SessionEffect},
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
        other @ (QueryEffect::LoadPostThread(_) | QueryEffect::LoadThreadsList(_)) => {
            spawn_thread_query(ctx, other, known_users);
        }
        QueryEffect::LoadPostForJump {
            generation,
            subdomain,
            post_id,
        } => spawn_load_post_for_jump(ctx, generation, subdomain, post_id),
        QueryEffect::LoadScheduledPosts {
            generation,
            request_id,
            subdomain,
            team_id,
        } => spawn_load_scheduled_posts(ctx, (generation, request_id, subdomain, team_id)),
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
        QueryEffect::LoadReminders(p) => spawn_reminder_task(ctx, ReminderTask::Load(p)),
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
        PostEffect::SendMessageWithAttachments(p) => spawn_send_message_with_attachments(ctx, p),
        other @ (PostEffect::SendThreadReply(_)
        | PostEffect::MarkThreadRead(_)
        | PostEffect::MarkAllThreadsRead { .. }
        | PostEffect::MarkThreadUnread(_)
        | PostEffect::SetThreadFollowing(_)) => spawn_thread_post_effect(ctx, other),
        PostEffect::EditPost { .. }
        | PostEffect::DeletePost { .. }
        | PostEffect::MarkChannelViewed { .. } => dispatch_post_misc(ctx, effect),
        PostEffect::AddReaction(p) => spawn_add_reaction(ctx, p),
        PostEffect::RemoveReaction(p) => spawn_remove_reaction(ctx, p),
        PostEffect::UpdateChannelNotifyProps(p) => spawn_update_channel_notify_props(ctx, p),
        PostEffect::UpdateCategoryMute(p) => spawn_update_category_mute(ctx, p),
        PostEffect::UpsertDraft(p) => ctx.spawn_draft_task(DraftWrite::Save(p)),
        PostEffect::DeleteDraft(p) => ctx.spawn_draft_task(DraftWrite::Delete(p)),
        PostEffect::SetPostFlagged(p) => spawn_set_post_flagged(ctx, p),
        PostEffect::SetPostReminder(p) => spawn_reminder_task(ctx, ReminderTask::Set(p)),
        PostEffect::DeleteReminder(p) => spawn_reminder_task(ctx, ReminderTask::Delete(p)),
        PostEffect::CreateScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Create(p)),
        PostEffect::UpdateScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Update(p)),
        PostEffect::DeleteScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Delete(p)),
        PostEffect::SendScheduledNow(p) => spawn_sched(ctx, ScheduledPostEffect::SendNow(p)),
        PostEffect::ExecuteCommand(p) => spawn_execute_command(ctx, p),
    }
}

fn spawn_sched(ctx: &RuntimeContext, effect: ScheduledPostEffect) {
    spawn_scheduled_post_effect(ctx, effect);
}

fn dispatch_post_misc(ctx: &RuntimeContext, effect: PostEffect) {
    match effect {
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
        PostEffect::MarkChannelViewed {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, generation, subdomain, channel_id, post_id),
        _ => {}
    }
}
