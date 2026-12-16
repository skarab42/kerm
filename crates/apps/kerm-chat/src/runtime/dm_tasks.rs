//! Asynchronous team user listing, user search, and DM channel creation task spawner.

use kerm_chat_api::ChatClient;
use kerm_chat_core::{
    loader::{LoadError, log_and_format_error},
    params::{CreateDirectChannelParams, SearchUsersParams},
};
use tracing::info;

use super::{RuntimeContext, load_error_to_action_with};
use crate::action::{Action, DmAction, QueryEffect};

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
    let (generation, request_id, result) = match effect {
        QueryEffect::ListTeamUsers {
            generation,
            subdomain,
            team_id,
            request_id,
        } => {
            let res = api
                .list_team_users(&subdomain, team_id, 0, 200)
                .await
                .map(|users| DmAction::TeamUsersLoaded {
                    generation,
                    request_id,
                    users,
                })
                .map_err(|err| log_and_format_error("list_team_users", &err));
            (generation, Some(request_id), res)
        }
        QueryEffect::SearchUsers(p) => (
            p.generation,
            Some(p.request_id),
            run_search_users(api, p).await,
        ),
        QueryEffect::CreateDirectChannel(p) => {
            (p.generation, None, run_create_direct_channel(api, p).await)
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
    let users = api
        .search_users(&p.subdomain, p.team_id, &p.term)
        .await
        .map_err(|err| log_and_format_error("search_users", &err))?;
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
    let channel = api
        .create_direct_channel(&p.subdomain, p.my_user_id, p.target_user_id)
        .await
        .map_err(|err| log_and_format_error("create_direct_channel", &err))?;
    info!(channel_id = %channel.id, target_user_id = %p.target_user_id, "direct channel ready");
    Ok(DmAction::DirectChannelCreated {
        generation: p.generation,
        channel: Box::new(channel),
        pending_message: p.pending_message,
    })
}
