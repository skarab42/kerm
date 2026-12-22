//! Asynchronous background refresh tasks for workspace metadata, drafts, servers, and conferences.

use std::time::Duration;

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    loader::{
        LoadError, load_channel_stats, load_conferences, load_deleted_posts, load_drafts,
        load_servers, refresh_custom_emojis, refresh_me, refresh_users,
    },
    sync::RefreshCoalescer,
};
use tracing::warn;
use uuid::Uuid;

use super::{RuntimeContext, draft_tasks::PendingDraftWrites, send_action, unauthorized_action};
use crate::action::{Action, QueryEffect, WorkspaceAction};

pub(super) const USER_REFRESH_DEBOUNCE: Duration = Duration::from_millis(50);
pub(super) const MAX_USER_REFRESH_BATCH: usize = 100;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct WorkspaceRefreshParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
}

pub(super) struct DraftsRefreshParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) team_id: Uuid,
    pub(super) me_id: Option<Uuid>,
    pub(super) draft_writes: PendingDraftWrites,
}

pub(super) fn spawn_workspace_refresh(
    ctx: &RuntimeContext,
    effect: QueryEffect,
    me_id: Option<Uuid>,
) {
    match effect {
        QueryEffect::RefreshMe {
            generation,
            subdomain,
        } => spawn_coalesced_refresh(
            ctx,
            &ctx.me_refresh,
            (generation, subdomain),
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
        } => spawn_refresh_users(ctx, generation, subdomain, user_ids),
        QueryEffect::RefreshCustomEmojis {
            generation,
            subdomain,
        } => spawn_coalesced_refresh(
            ctx,
            &ctx.custom_emojis_refresh,
            (generation, subdomain),
            |api, sub| async move { refresh_custom_emojis(&api, &sub).await },
            |generation, emojis| {
                Action::Workspace(WorkspaceAction::CustomEmojisRefreshed { generation, emojis })
            },
        ),
        other => spawn_reconnect_resync_refresh(ctx, other, me_id),
    }
}

fn spawn_reconnect_resync_refresh(ctx: &RuntimeContext, effect: QueryEffect, me_id: Option<Uuid>) {
    match effect {
        QueryEffect::LoadChannelStats {
            generation,
            subdomain,
            channel_id,
            broadcast_check_request_id,
        } => spawn_load_channel_stats(
            ctx,
            generation,
            subdomain,
            channel_id,
            broadcast_check_request_id,
        ),
        QueryEffect::RefreshDeletedPosts {
            generation,
            subdomain,
            channel_id,
            since_ms,
        } => spawn_refresh_deleted_posts(ctx, generation, subdomain, channel_id, since_ms),
        QueryEffect::RefreshDrafts {
            generation,
            subdomain,
            team_id,
        } => spawn_refresh_drafts(ctx, generation, subdomain, team_id, me_id),
        QueryEffect::RefreshServers { generation } => spawn_refresh_servers(ctx, generation),
        QueryEffect::RefreshConferences {
            generation,
            subdomain,
        } => spawn_coalesced_refresh(
            ctx,
            &ctx.conferences_refresh,
            (generation, subdomain),
            |api, sub| async move { load_conferences(&api, &sub).await },
            |generation, conferences| {
                let action = WorkspaceAction::ConferencesRefreshed {
                    generation,
                    conferences,
                };
                Action::Workspace(action)
            },
        ),
        _ => {}
    }
}

fn spawn_load_channel_stats(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    broadcast_check_request_id: Option<u64>,
) {
    ctx.spawn_api_action(move |api, _env_display| {
        load_channel_stats_action(
            api,
            generation,
            subdomain,
            channel_id,
            broadcast_check_request_id,
        )
    });
}

async fn load_channel_stats_action(
    api: ChatClient,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    broadcast_check_request_id: Option<u64>,
) -> Option<Action> {
    let member_count = match load_channel_stats(&api, &subdomain, channel_id).await {
        Ok(stats) => Some(stats.member_count),
        Err(err) => {
            warn!(
                %channel_id,
                error = %err,
                "channel stats fetch failed; falling back without member count"
            );
            broadcast_check_request_id?;
            None
        }
    };
    Some(Action::Workspace(WorkspaceAction::ChannelStatsLoaded {
        generation,
        channel_id,
        broadcast_check_request_id,
        member_count,
    }))
}

fn spawn_refresh_deleted_posts(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    since_ms: u64,
) {
    ctx.spawn_api_action(move |api, env_display| async move {
        match load_deleted_posts(&api, &subdomain, channel_id, since_ms).await {
            Ok(post_ids) => Some(Action::Workspace(WorkspaceAction::DeletedPostsRefreshed {
                generation,
                channel_id,
                post_ids,
            })),
            Err(err) => {
                warn!(
                    %channel_id,
                    since_ms,
                    error = %err,
                    "failed to refresh deleted posts"
                );
                unauthorized_action(&err, &env_display, generation)
            }
        }
    });
}

fn spawn_refresh_drafts(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    me_id: Option<Uuid>,
) {
    let params = DraftsRefreshParams {
        generation,
        subdomain,
        team_id,
        me_id,
        draft_writes: ctx.pending_draft_writes(),
    };
    ctx.spawn_coalesced_api_action(
        &ctx.drafts_refresh,
        params,
        |api, env_display, next| async move {
            next.draft_writes
                .wait_for_workspace_opt(&next.subdomain, next.me_id)
                .await;
            match load_drafts(&api, &next.subdomain, next.team_id).await {
                Ok(drafts) => Some(Action::Workspace(WorkspaceAction::DraftsRefreshed {
                    generation: next.generation,
                    drafts,
                })),
                Err(err) => {
                    warn!(
                        subdomain = %next.subdomain,
                        team_id = %next.team_id,
                        error = %err,
                        "failed to refresh drafts"
                    );
                    unauthorized_action(&err, &env_display, next.generation)
                }
            }
        },
    );
}

fn spawn_refresh_servers(ctx: &RuntimeContext, generation: u64) {
    ctx.spawn_coalesced_api_action(
        &ctx.servers_refresh,
        generation,
        |api, env_display, next_gen| async move {
            match load_servers(&api).await {
                Ok(servers) => Some(Action::Workspace(WorkspaceAction::ServersRefreshed {
                    generation: next_gen,
                    servers,
                })),
                Err(err) => {
                    warn!(error = %err, "failed to refresh servers");
                    unauthorized_action(&err, &env_display, next_gen)
                }
            }
        },
    );
}

fn spawn_coalesced_refresh<T, F, Fut>(
    ctx: &RuntimeContext,
    coalescer: &RefreshCoalescer<WorkspaceRefreshParams>,
    (generation, subdomain): (u64, Subdomain),
    mut fetch: F,
    map_ok: fn(u64, T) -> Action,
) where
    T: Send + 'static,
    F: FnMut(ChatClient, Subdomain) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, LoadError>> + Send,
{
    let params = WorkspaceRefreshParams {
        generation,
        subdomain,
    };
    ctx.spawn_coalesced_api_action(coalescer, params, move |api, env_display, next| {
        let fut = fetch(api, next.subdomain);
        let generation = next.generation;
        async move {
            match fut.await {
                Ok(value) => Some(map_ok(generation, value)),
                Err(err) => {
                    warn!(error = %err, "failed to refresh workspace metadata");
                    unauthorized_action(&err, &env_display, generation)
                }
            }
        }
    });
}

fn spawn_refresh_users(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_ids: Vec<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.env_display();
    let meta = WorkspaceRefreshParams {
        generation,
        subdomain,
    };
    ctx.users_refresh
        .enqueue_and_spawn(meta, user_ids, move |next, batch| {
            let api = api.clone();
            let tx = tx.clone();
            let env_display = env_display.clone();
            async move {
                let action = match refresh_users(&api, &next.subdomain, &batch).await {
                    Ok(users) => Some(Action::Workspace(WorkspaceAction::UsersRefreshed {
                        generation: next.generation,
                        users,
                    })),
                    Err(err) => unauthorized_action(&err, &env_display, next.generation),
                };
                let Some(action) = action else {
                    return false;
                };
                let stop_pending = matches!(
                    action,
                    Action::Workspace(WorkspaceAction::AuthFailed { .. })
                );
                send_action(&tx, action).await;
                stop_pending
            }
        });
}
