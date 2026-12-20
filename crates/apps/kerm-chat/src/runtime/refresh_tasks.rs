//! Asynchronous background refresh tasks for user profiles and custom emojis.

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    loader::{LoadError, refresh_custom_emojis, refresh_me, refresh_users},
    sync::RefreshCoalescer,
};

use super::{RuntimeContext, unauthorized_action};
use crate::action::{Action, QueryEffect, WorkspaceAction};

pub(super) struct WorkspaceRefreshParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
}

pub(super) fn spawn_profile_or_emoji_refresh(ctx: &RuntimeContext, effect: QueryEffect) {
    match effect {
        QueryEffect::RefreshMe {
            generation,
            subdomain,
        } => spawn_coalesced_refresh(
            ctx,
            &ctx.me_refresh,
            WorkspaceRefreshParams {
                generation,
                subdomain,
            },
            |api, sub| async move { refresh_me(&api, &sub).await },
            |g, me| {
                Action::Workspace(WorkspaceAction::MeRefreshed {
                    generation: g,
                    me: Box::new(me),
                })
            },
        ),
        QueryEffect::RefreshUsers {
            generation,
            subdomain,
            user_ids,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            match refresh_users(&api, &subdomain, &user_ids).await {
                Ok(users) => Some(Action::Workspace(WorkspaceAction::UsersRefreshed {
                    generation,
                    users,
                })),
                Err(err) => unauthorized_action(&err, &env_display, generation),
            }
        }),
        QueryEffect::RefreshCustomEmojis {
            generation,
            subdomain,
        } => spawn_coalesced_refresh(
            ctx,
            &ctx.custom_emojis_refresh,
            WorkspaceRefreshParams {
                generation,
                subdomain,
            },
            |api, sub| async move { refresh_custom_emojis(&api, &sub).await },
            |generation, emojis| {
                Action::Workspace(WorkspaceAction::CustomEmojisRefreshed { generation, emojis })
            },
        ),
        _ => {}
    }
}

fn spawn_coalesced_refresh<T, F, Fut>(
    ctx: &RuntimeContext,
    coalescer: &RefreshCoalescer<WorkspaceRefreshParams>,
    params: WorkspaceRefreshParams,
    mut fetch: F,
    map_ok: fn(u64, T) -> Action,
) where
    T: Send + 'static,
    F: FnMut(ChatClient, Subdomain) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, LoadError>> + Send,
{
    ctx.spawn_coalesced_api_action(coalescer, params, move |api, env_display, next| {
        let fut = fetch(api, next.subdomain);
        let generation = next.generation;
        async move {
            match fut.await {
                Ok(value) => Some(map_ok(generation, value)),
                Err(err) => unauthorized_action(&err, &env_display, generation),
            }
        }
    });
}
