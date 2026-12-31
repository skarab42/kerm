//! Exhaustive TEA effect dispatcher routing each [`Effect`] to its async task or session handler.

use std::collections::HashSet;

use kerm_chat_rt::RealtimeCommand;
use kerm_tui::TerminalSession;
use uuid::Uuid;

use super::{
    RuntimeContext,
    ack_tasks::spawn_set_post_acknowledgement,
    api_tasks::{
        RefreshChannelsParams, spawn_load_post_for_jump, spawn_load_posts, spawn_mark_viewed,
        spawn_paged_posts_query, spawn_refresh_channels, spawn_refresh_statuses,
        spawn_send_message,
    },
    category_tasks::{CategoryTask, spawn_category_task},
    channel_info_tasks::spawn_channel_info_effect,
    channel_lifecycle_tasks::{
        dispatch_channel_lifecycle_query, spawn_channel_mutation, spawn_join_channel,
    },
    config_effects::dispatch_preference_or_notify_effect,
    dm_tasks::{cancel_mention_search, spawn_dm_effect, spawn_mention_search},
    draft_tasks::DraftWrite,
    edit_history_tasks::{spawn_load_post_edit_history, spawn_restore_post_version},
    mark_all_read_task::{spawn_mark_all_read, spawn_mark_channels_read},
    meet_tasks::spawn_meet_effect,
    move_thread_tasks::spawn_move_thread,
    mutation_tasks::{
        dispatch_status_effect, spawn_add_reaction, spawn_delete_post, spawn_edit_post,
        spawn_execute_command, spawn_forward_post, spawn_mark_post_unread, spawn_remove_reaction,
        spawn_update_channel_notify_props,
    },
    pin_tasks::{spawn_load_pinned_posts, spawn_set_post_pinned},
    refresh_tasks::spawn_workspace_refresh,
    reminder_tasks::{ReminderTask, spawn_reminder_task},
    scheduled_tasks::{
        ScheduledPostEffect, spawn_load_scheduled_posts, spawn_scheduled_post_effect as spawn_sched,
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
    action::{ChannelInfoEffect, Effect, PostEffect, QueryEffect, SessionEffect},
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
                    | QueryEffect::SearchFiles(_)
                    | QueryEffect::SearchMentions(_)
                    | QueryEffect::LoadFlaggedPosts(_)
                    | QueryEffect::LoadPinnedPosts(_)
            ) | Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(_))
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
        Effect::ChannelInfo(effect) => spawn_channel_info_effect(ctx, effect, known_users),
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
            parent_id,
            user_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::SendTyping {
                channel_id,
                parent_id,
                user_id,
            },
        ),
        SessionEffect::SwitchWorkspace {
            subdomain,
            request_id,
        } => handle_switch_workspace(ctx, subdomain, request_id),
        effect @ SessionEffect::JoinChannel { .. } => spawn_join_channel(ctx, effect),
        effect @ (SessionEffect::CreateChannel { .. }
        | SessionEffect::PatchChannel { .. }
        | SessionEffect::ArchiveChannel { .. }
        | SessionEffect::RestoreChannel { .. }
        | SessionEffect::UpdateChannelPrivacy { .. }) => {
            spawn_channel_mutation(ctx, effect);
        }
        other => dispatch_preference_or_notify_effect(session, ctx, other),
    }
}

fn dispatch_query_effect(
    ctx: &mut RuntimeContext,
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
        } => spawn_channels_query(ctx, (generation, subdomain, team_id, me_id), known_users),
        QueryEffect::RefreshStatuses {
            generation,
            subdomain,
            user_ids,
        } => spawn_refresh_statuses(ctx, generation, subdomain, user_ids),
        other @ (QueryEffect::LoadChannelStats { .. }
        | QueryEffect::RefreshMe { .. }
        | QueryEffect::RefreshUsers { .. }
        | QueryEffect::RefreshCustomEmojis { .. }
        | QueryEffect::RefreshDeletedPosts { .. }
        | QueryEffect::RefreshDrafts { .. }
        | QueryEffect::RefreshServers { .. }
        | QueryEffect::RefreshConferences { .. }) => spawn_workspace_refresh(ctx, other, me_id),
        other @ (QueryEffect::SearchPosts(_)
        | QueryEffect::SearchFiles(_)
        | QueryEffect::SearchMentions(_)
        | QueryEffect::LoadFlaggedPosts(_)) => spawn_search_effect(ctx, other, known_users),
        QueryEffect::LoadPinnedPosts(p) => spawn_load_pinned_posts(ctx, p, known_users),
        QueryEffect::LoadPostEditHistory(p) => spawn_load_post_edit_history(ctx, p),
        QueryEffect::LoadReminders(p) => spawn_reminder_task(ctx, ReminderTask::Load(p)),
        other => dispatch_aux_query_effect(ctx, other),
    }
}

fn dispatch_aux_query_effect(ctx: &mut RuntimeContext, effect: QueryEffect) {
    match effect {
        other @ (QueryEffect::ListTeamUsers { .. }
        | QueryEffect::SearchUsers(_)
        | QueryEffect::SearchGroupChannels(_)
        | QueryEffect::CreateDirectChannel(_)
        | QueryEffect::CreateGroupChannel(_)
        | QueryEffect::SetConversationVisibility(_)) => spawn_dm_effect(ctx, other),
        QueryEffect::SearchMentionUsers(params) => spawn_mention_search(ctx, params),
        QueryEffect::CancelMentionSearch => cancel_mention_search(ctx),
        other @ (QueryEffect::BrowseChannels(_)
        | QueryEffect::CancelBrowseChannels
        | QueryEffect::LoadSwitcherPublicChannels(_)
        | QueryEffect::CancelSwitcherChannelSearch
        | QueryEffect::ConvertGroupMessage(_)) => {
            dispatch_channel_lifecycle_query(ctx, other);
        }
        _ => {}
    }
}

fn spawn_channels_query(
    ctx: &RuntimeContext,
    (generation, subdomain, team_id, me_id): (u64, kerm_chat_api::Subdomain, Uuid, Option<Uuid>),
    known_users: &HashSet<Uuid>,
) {
    spawn_refresh_channels(
        ctx,
        RefreshChannelsParams {
            generation,
            subdomain,
            team_id,
            me_id,
        },
        known_users,
    );
}

fn dispatch_post_effect(ctx: &mut RuntimeContext, effect: PostEffect) {
    match effect {
        PostEffect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
            priority,
            draft_policy,
        } => spawn_send_message(
            ctx,
            (generation, subdomain, channel_id),
            (message, priority),
            draft_policy,
        ),
        PostEffect::SendMessageWithAttachments(p) => spawn_send_message_with_attachments(ctx, p),
        other @ (PostEffect::SendThreadReply(_)
        | PostEffect::MarkThreadRead(_)
        | PostEffect::MarkAllThreadsRead { .. }
        | PostEffect::MarkThreadUnread(_)
        | PostEffect::SetThreadFollowing(_)) => spawn_thread_post_effect(ctx, other),
        PostEffect::AddReaction(p) => spawn_add_reaction(ctx, p),
        PostEffect::RemoveReaction(p) => spawn_remove_reaction(ctx, p),
        PostEffect::UpdateChannelNotifyProps(p) => spawn_update_channel_notify_props(ctx, p),
        PostEffect::CreateCategory(p) => spawn_category_task(ctx, CategoryTask::Create(p)),
        PostEffect::DeleteCategory(p) => spawn_category_task(ctx, CategoryTask::Delete(p)),
        PostEffect::UpdateCategory(p) => spawn_category_task(ctx, CategoryTask::UpdateOne(p)),
        PostEffect::UpdateCategories(p) => spawn_category_task(ctx, CategoryTask::UpdateMany(p)),
        PostEffect::UpdateCategoryOrder(p) => spawn_category_task(ctx, CategoryTask::Reorder(p)),
        PostEffect::SetShowUnreadSection(p) => {
            spawn_category_task(ctx, CategoryTask::SetShowUnreadSection(p));
        }
        PostEffect::SetCollapsePreviews(p) => {
            super::media_tasks::spawn_set_collapse_previews(ctx, p);
        }
        PostEffect::UpsertDraft(p) => ctx.spawn_draft_task(DraftWrite::Save(p)),
        PostEffect::DeleteDraft(p) => ctx.spawn_draft_task(DraftWrite::Delete(p)),
        PostEffect::SetPostFlagged(p) => spawn_set_post_flagged(ctx, p),
        PostEffect::SetPostPinned(p) => spawn_set_post_pinned(ctx, p),
        PostEffect::SetPostAcknowledgement(p) => spawn_set_post_acknowledgement(ctx, p),
        PostEffect::SetPostReminder(p) => spawn_reminder_task(ctx, ReminderTask::Set(p)),
        PostEffect::DeleteReminder(p) => spawn_reminder_task(ctx, ReminderTask::Delete(p)),
        PostEffect::CreateScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Create(p)),
        PostEffect::UpdateScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Update(p)),
        PostEffect::DeleteScheduledPost(p) => spawn_sched(ctx, ScheduledPostEffect::Delete(p)),
        PostEffect::SendScheduledNow(p) => spawn_sched(ctx, ScheduledPostEffect::SendNow(p)),
        other => dispatch_post_misc(ctx, other),
    }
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
        PostEffect::ForwardPost(params) => spawn_forward_post(ctx, params),
        PostEffect::MoveThread(params) => spawn_move_thread(ctx, params),
        PostEffect::RestorePostVersion(params) => spawn_restore_post_version(ctx, params),
        PostEffect::ExecuteCommand(params) => spawn_execute_command(ctx, params),
        PostEffect::MarkChannelViewed {
            generation,
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, generation, subdomain, channel_id, post_id),
        PostEffect::MarkAllRead(params) => spawn_mark_all_read(ctx, params),
        PostEffect::MarkChannelsRead(params) => spawn_mark_channels_read(ctx, params),
        PostEffect::MarkPostUnread(params) => spawn_mark_post_unread(ctx, params),
        _ => {}
    }
}
