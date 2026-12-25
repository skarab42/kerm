//! Asynchronous channel browsing, Quick Switcher public channel discovery, and channel join
//! task spawners.

use std::time::Duration;

use kerm_chat_api::{ChatClient, Subdomain, models::channel::Channel};
use kerm_chat_core::{
    channel_lifecycle::BrowseChannelFilter,
    loader::{
        LoadError, create_channel, is_quota_or_forbidden_error, join_channel,
        list_public_team_channels, patch_channel, search_channels,
    },
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action, unauthorized_action};
use crate::action::{
    Action, ChannelLifecycleAction, QueryEffect, SessionEffect,
    params::{BrowseChannelsParams, SwitcherChannelsParams},
};

/// Debounce interval before issuing a server-side channel search while typing.
const CHANNEL_SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// Page size for `/browse` channel queries.
const BROWSE_CHANNELS_PER_PAGE: u32 = 50;

/// Page size for initial `Ctrl+K` public channel discovery.
const SWITCHER_CHANNELS_PER_PAGE: u32 = 100;

enum ChannelSearchJob {
    Browse(BrowseChannelsParams),
    Switcher(SwitcherChannelsParams),
}

impl ChannelSearchJob {
    const fn debounced(&self) -> bool {
        match self {
            Self::Browse(p) => p.debounced,
            Self::Switcher(p) => p.debounced,
        }
    }

    async fn run(&self, api: &ChatClient, env_display: &str) -> Action {
        match self {
            Self::Browse(p) => {
                let outcome = fetch_channels(
                    api,
                    (&p.subdomain, p.team_id),
                    p.filter,
                    &p.query,
                    BROWSE_CHANNELS_PER_PAGE,
                )
                .await;
                map_browse_outcome(p, env_display, outcome)
            }
            Self::Switcher(p) => {
                let per_page = if p.query.trim().is_empty() {
                    SWITCHER_CHANNELS_PER_PAGE
                } else {
                    BROWSE_CHANNELS_PER_PAGE
                };
                let outcome = fetch_channels(
                    api,
                    (&p.subdomain, p.team_id),
                    BrowseChannelFilter::Public,
                    &p.query,
                    per_page,
                )
                .await;
                map_switcher_outcome(p, env_display, outcome)
            }
        }
    }
}

/// Dispatches channel browse and Quick Switcher public channel query effects.
pub(super) fn dispatch_channel_lifecycle_query(ctx: &mut RuntimeContext, effect: QueryEffect) {
    match effect {
        QueryEffect::BrowseChannels(p) => {
            spawn_channel_search(ctx, ChannelSearchJob::Browse(p));
        }
        QueryEffect::CancelBrowseChannels => abort_slot(&mut ctx.browse_channels_task),
        QueryEffect::LoadSwitcherPublicChannels(p) => {
            spawn_channel_search(ctx, ChannelSearchJob::Switcher(p));
        }
        QueryEffect::CancelSwitcherChannelSearch => abort_slot(&mut ctx.switcher_channels_task),
        _ => {}
    }
}

fn abort_slot(slot: &mut Option<tokio::task::JoinHandle<()>>) {
    if let Some(handle) = slot.take() {
        handle.abort();
    }
}

fn spawn_channel_search(ctx: &mut RuntimeContext, job: ChannelSearchJob) {
    let is_browse = matches!(job, ChannelSearchJob::Browse(_));
    abort_slot(if is_browse {
        &mut ctx.browse_channels_task
    } else {
        &mut ctx.switcher_channels_task
    });
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let (tx, env_display) = (ctx.tx.clone(), ctx.env_display());
    let handle = tokio::spawn(async move {
        if job.debounced() {
            tokio::time::sleep(CHANNEL_SEARCH_DEBOUNCE).await;
        }
        let action = job.run(&api, &env_display).await;
        send_action(&tx, action).await;
    });
    if is_browse {
        ctx.browse_channels_task = Some(handle);
    } else {
        ctx.switcher_channels_task = Some(handle);
    }
}

async fn fetch_channels(
    api: &ChatClient,
    (subdomain, team_id): (&Subdomain, Uuid),
    filter: BrowseChannelFilter,
    query: &str,
    per_page: u32,
) -> Result<Vec<Channel>, LoadError> {
    if query.trim().is_empty() && filter == BrowseChannelFilter::Public {
        list_public_team_channels(api, subdomain, team_id, 0, per_page).await
    } else {
        let req = filter.to_search_request(team_id, query, 0, per_page);
        search_channels(api, subdomain, &req).await
    }
}

fn map_browse_outcome(
    params: &BrowseChannelsParams,
    env_display: &str,
    outcome: Result<Vec<Channel>, LoadError>,
) -> Action {
    match outcome {
        Ok(channels) => Action::ChannelLifecycle(ChannelLifecycleAction::BrowseLoaded {
            generation: params.generation,
            search_gen: params.search_gen,
            channels,
        }),
        Err(err) => load_error_to_action_with(&err, env_display, params.generation, |message| {
            Action::ChannelLifecycle(ChannelLifecycleAction::BrowseFailed {
                generation: params.generation,
                search_gen: params.search_gen,
                message,
            })
        }),
    }
}

fn map_switcher_outcome(
    params: &SwitcherChannelsParams,
    env_display: &str,
    outcome: Result<Vec<Channel>, LoadError>,
) -> Action {
    match outcome {
        Ok(channels) => Action::ChannelLifecycle(ChannelLifecycleAction::SwitcherChannelsLoaded {
            generation: params.generation,
            search_gen: params.search_gen,
            channels,
        }),
        Err(err) => {
            if let Some(auth_action) = unauthorized_action(&err, env_display, params.generation) {
                auth_action
            } else {
                tracing::warn!(
                    error = ?err.reason,
                    query = %params.query,
                    "switcher public channel fetch failed"
                );
                Action::ChannelLifecycle(ChannelLifecycleAction::SwitcherChannelsFailed {
                    generation: params.generation,
                    search_gen: params.search_gen,
                })
            }
        }
    }
}

/// Spawns `POST /api/v4/channels/:channelId/members` to join a public channel.
pub(super) fn spawn_join_channel(ctx: &RuntimeContext, effect: SessionEffect) {
    if let SessionEffect::JoinChannel {
        generation,
        subdomain,
        channel,
        user_id,
        open_after_join,
    } = effect
    {
        ctx.spawn_api_action(move |api, env_display| {
            run_join_channel(
                api,
                env_display,
                (generation, subdomain, channel, user_id, open_after_join),
            )
        });
    }
}

async fn run_join_channel(
    api: ChatClient,
    env_display: String,
    (generation, subdomain, channel, user_id, open_after_join): (
        u64,
        Subdomain,
        Box<Channel>,
        Uuid,
        bool,
    ),
) -> Option<Action> {
    let channel_id = channel.id;
    let action = match join_channel(&api, &subdomain, channel_id, user_id).await {
        Ok(_) => Action::ChannelLifecycle(ChannelLifecycleAction::Joined {
            generation,
            channel,
            open_after_join,
        }),
        Err(err) => load_error_to_action_with(&err, &env_display, generation, |msg| {
            Action::ChannelLifecycle(ChannelLifecycleAction::JoinFailed(
                generation, channel_id, msg,
            ))
        }),
    };
    Some(action)
}

/// Spawns `POST /api/v4/channels` or `PUT /api/v4/channels/:channelId/patch`.
pub(super) fn spawn_channel_mutation(ctx: &RuntimeContext, effect: SessionEffect) {
    match effect {
        SessionEffect::CreateChannel {
            generation,
            subdomain,
            request,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(match create_channel(&api, &subdomain, &request).await {
                Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::Created {
                    generation,
                    channel: Box::new(channel),
                }),
                Err(err) => {
                    let is_quota = is_quota_or_forbidden_error(&err);
                    load_error_to_action_with(&err, &env_display, generation, |message| {
                        mutation_failed(generation, MutationFailureKind::Create(is_quota), message)
                    })
                }
            })
        }),
        SessionEffect::PatchChannel {
            generation,
            subdomain,
            channel_id,
            field,
            request,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(
                match patch_channel(&api, &subdomain, channel_id, &request).await {
                    Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::Patched {
                        generation,
                        channel: Box::new(channel),
                        field,
                    }),
                    Err(err) => {
                        load_error_to_action_with(&err, &env_display, generation, |message| {
                            mutation_failed(
                                generation,
                                MutationFailureKind::Patch(channel_id),
                                message,
                            )
                        })
                    }
                },
            )
        }),
        _ => {}
    }
}

#[derive(Clone, Copy)]
enum MutationFailureKind {
    Create(bool),
    Patch(Uuid),
}

const fn mutation_failed(generation: u64, kind: MutationFailureKind, message: String) -> Action {
    Action::ChannelLifecycle(match kind {
        MutationFailureKind::Create(is_quota) => ChannelLifecycleAction::CreateFailed {
            generation,
            message,
            is_quota,
        },
        MutationFailureKind::Patch(channel_id) => ChannelLifecycleAction::PatchFailed {
            generation,
            channel_id,
            message,
        },
    })
}
