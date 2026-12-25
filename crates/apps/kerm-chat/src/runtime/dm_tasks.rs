//! Asynchronous team user listing, user search, and DM channel creation task spawner.

use std::time::Duration;

use kerm_chat_api::ChatClient;
use kerm_chat_core::loader::{
    LoadError, create_direct_channel, create_group_channel, list_team_users, search_group_channels,
    search_users, set_conversation_visibility,
};

use super::{RuntimeContext, load_error_to_action_with, send_action, unauthorized_action};
use crate::action::{
    Action, DmAction, MentionSearchAction, QueryEffect,
    params::{
        CreateDirectChannelParams, CreateGroupChannelParams, SearchGroupChannelsParams,
        SearchMentionUsersParams, SearchUsersParams, SetConversationVisibilityParams,
    },
};

/// Debounce interval before issuing a server-side `@mention` user search.
pub(super) const MENTION_SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// Cancels any pending debounced `@mention` user search task.
pub(super) fn cancel_mention_search(ctx: &mut RuntimeContext) {
    if let Some(handle) = ctx.mention_search_task.take() {
        handle.abort();
    }
}

/// Schedules a debounced (`250ms`) server-side user search for `@mention` autocomplete,
/// cancelling any previously pending mention search task.
pub(super) fn spawn_mention_search(ctx: &mut RuntimeContext, params: SearchMentionUsersParams) {
    cancel_mention_search(ctx);
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.env_display();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(MENTION_SEARCH_DEBOUNCE).await;
        let action =
            match search_users(&api, &params.subdomain, params.team_id, &params.query).await {
                Ok(users) => Action::MentionSearch(MentionSearchAction::Loaded {
                    generation: params.generation,
                    query: params.query,
                    users,
                }),
                Err(err) => {
                    if let Some(auth_action) =
                        unauthorized_action(&err, &env_display, params.generation)
                    {
                        auth_action
                    } else {
                        tracing::warn!(
                            error = ?err.reason,
                            query = %params.query,
                            "mention user search failed"
                        );
                        Action::MentionSearch(MentionSearchAction::Failed {
                            generation: params.generation,
                            query: params.query,
                        })
                    }
                }
            };
        send_action(&tx, action).await;
    });
    ctx.mention_search_task = Some(handle);
}

pub(super) fn spawn_dm_effect(ctx: &RuntimeContext, effect: QueryEffect) {
    ctx.spawn_api_action(move |api, env_display| async move {
        execute_dm_query(&api, &env_display, effect).await
    });
}

async fn execute_dm_query(
    api: &ChatClient,
    env_display: &str,
    effect: QueryEffect,
) -> Option<Action> {
    if let QueryEffect::SetConversationVisibility(p) = effect {
        return Some(run_set_conversation_visibility(api, env_display, p).await);
    }
    let (generation, request_id, result) = match effect {
        QueryEffect::ListTeamUsers {
            generation,
            subdomain,
            team_id,
            request_id,
        } => {
            let res = list_team_users(api, &subdomain, team_id)
                .await
                .map(|users| DmAction::TeamUsersLoaded {
                    generation,
                    request_id,
                    users,
                });
            (generation, Some(request_id), res)
        }
        QueryEffect::SearchUsers(p) => (
            p.generation,
            Some(p.request_id),
            run_search_users(api, p).await,
        ),
        QueryEffect::SearchGroupChannels(p) => (
            p.generation,
            Some(p.request_id),
            run_search_group_channels(api, p).await,
        ),
        QueryEffect::CreateDirectChannel(p) => {
            (p.generation, None, run_create_direct_channel(api, p).await)
        }
        QueryEffect::CreateGroupChannel(p) => {
            (p.generation, None, run_create_group_channel(api, p).await)
        }
        _ => return None,
    };
    Some(match result {
        Ok(dm_action) => Action::Dm(dm_action),
        Err(err) => load_error_to_action_with(&err, env_display, generation, |msg| {
            Action::Dm(DmAction::Failed(generation, request_id, msg))
        }),
    })
}

async fn run_search_users(api: &ChatClient, p: SearchUsersParams) -> Result<DmAction, LoadError> {
    let users = search_users(api, &p.subdomain, p.team_id, &p.term).await?;
    Ok(DmAction::UsersSearched {
        generation: p.generation,
        request_id: p.request_id,
        query: p.term,
        users,
        direct_command: p.direct_command,
        pending_message: p.pending_message,
    })
}

async fn run_create_direct_channel(
    api: &ChatClient,
    p: CreateDirectChannelParams,
) -> Result<DmAction, LoadError> {
    let channel = create_direct_channel(api, &p.subdomain, p.my_user_id, p.target_user_id).await?;
    Ok(DmAction::DirectChannelCreated {
        generation: p.generation,
        channel: Box::new(channel),
        pending_message: p.pending_message,
    })
}

async fn run_search_group_channels(
    api: &ChatClient,
    p: SearchGroupChannelsParams,
) -> Result<DmAction, LoadError> {
    let channels = search_group_channels(api, &p.subdomain, &p.term).await?;
    Ok(DmAction::GroupChannelsSearched {
        generation: p.generation,
        request_id: p.request_id,
        channels,
    })
}

async fn run_create_group_channel(
    api: &ChatClient,
    p: CreateGroupChannelParams,
) -> Result<DmAction, LoadError> {
    let channel = create_group_channel(api, &p.subdomain, &p.user_ids).await?;
    Ok(DmAction::GroupChannelCreated {
        generation: p.generation,
        channel: Box::new(channel),
        pending_message: p.pending_message,
    })
}

async fn run_set_conversation_visibility(
    api: &ChatClient,
    env_display: &str,
    p: SetConversationVisibilityParams,
) -> Action {
    let SetConversationVisibilityParams {
        generation,
        subdomain,
        channel_id,
        preference,
        visible,
        label,
    } = p;
    if let Err(err) = set_conversation_visibility(api, &subdomain, &preference).await {
        return load_error_to_action_with(&err, env_display, generation, |message| {
            visibility_failed(generation, channel_id, visible, message)
        });
    }
    Action::Dm(DmAction::ConversationVisibilityUpdated {
        generation,
        visible,
        label,
    })
}

const fn visibility_failed(
    generation: u64,
    channel_id: uuid::Uuid,
    visible: bool,
    message: String,
) -> Action {
    Action::Dm(DmAction::ConversationVisibilityFailed {
        generation,
        channel_id,
        visible,
        message,
    })
}
