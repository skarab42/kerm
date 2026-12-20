//! Asynchronous global search, flagged-post loading, and ordered bookmark toggle task spawners.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use kerm_chat_core::{
    loader::{load_flagged_posts, load_search_posts, set_post_flagged},
    sync::WriteBarrier,
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{Action, QueryEffect, SearchAction, params::SetPostFlaggedParams};

/// Workspace, authenticated member, and target post for serialized bookmark writes.
pub(super) type BookmarkTaskKey = (Subdomain, Uuid, Uuid);

struct PostListQueryJob {
    generation: u64,
    request_id: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    terms: Option<String>,
    background: bool,
    pending_bookmarks: WriteBarrier,
}

pub(super) fn spawn_search_effect(
    ctx: &RuntimeContext,
    effect: QueryEffect,
    known_users: &HashSet<Uuid>,
) {
    let job = match effect {
        QueryEffect::SearchPosts(p) => PostListQueryJob {
            generation: p.generation,
            request_id: p.request_id,
            subdomain: p.subdomain,
            team_id: p.team_id,
            terms: Some(p.terms),
            background: false,
            pending_bookmarks: WriteBarrier::default(),
        },
        QueryEffect::LoadFlaggedPosts(p) => {
            let pending_bookmarks = ctx
                .bookmark_tasks
                .barrier_matching(|(sub, _, _)| sub == &p.subdomain);
            PostListQueryJob {
                generation: p.generation,
                request_id: p.request_id,
                subdomain: p.subdomain,
                team_id: p.team_id,
                terms: None,
                background: p.background,
                pending_bookmarks,
            }
        }
        _ => return,
    };
    spawn_post_list_query(ctx, job, known_users);
}

fn spawn_post_list_query(ctx: &RuntimeContext, job: PostListQueryJob, known_users: &HashSet<Uuid>) {
    let known = known_users.clone();
    ctx.spawn_api_action(move |api, env_display| async move {
        job.pending_bookmarks.wait().await;
        let is_search = job.terms.is_some();
        let result = match &job.terms {
            Some(terms) => {
                load_search_posts(&api, &job.subdomain, job.team_id, terms, &known).await
            }
            None => load_flagged_posts(&api, &job.subdomain, job.team_id, &known).await,
        };
        let (generation, request_id) = (job.generation, job.request_id);
        let action = match result {
            Ok((posts, users)) if is_search => Action::Search(SearchAction::SearchLoaded {
                generation,
                request_id,
                posts,
                users,
            }),
            Ok((posts, users)) => Action::Search(SearchAction::FlaggedLoaded {
                generation,
                request_id,
                posts,
                users,
                background: job.background,
            }),
            Err(err) => load_error_to_action_with(&err, &env_display, generation, |message| {
                if is_search {
                    Action::Search(SearchAction::SearchFailed {
                        generation,
                        request_id,
                        message,
                    })
                } else {
                    Action::Search(SearchAction::FlaggedFailed {
                        generation,
                        request_id,
                        message,
                        background: job.background,
                    })
                }
            }),
        };
        Some(action)
    });
}

const fn flag_failed(
    generation: u64,
    request_id: u64,
    post_id: Uuid,
    attempted_flagged: bool,
    message: String,
) -> Action {
    Action::Search(SearchAction::SetFlaggedFailed {
        generation,
        request_id,
        post_id,
        attempted_flagged,
        message,
    })
}

/// Serializes bookmark toggles per `(subdomain, user_id, post_id)` so rapid save/unsave
/// requests reach the server in user intent order.
pub(super) fn spawn_set_post_flagged(ctx: &mut RuntimeContext, params: SetPostFlaggedParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let SetPostFlaggedParams {
        generation,
        request_id,
        subdomain,
        user_id,
        post_id,
        flagged,
    } = params;
    let key = (subdomain.clone(), user_id, post_id);
    let tx = ctx.tx.clone();
    let env_display = ctx.env_display();
    ctx.bookmark_tasks.spawn(
        key,
        async move { set_post_flagged(&api, &subdomain, user_id, post_id, flagged).await },
        move |result| async move {
            if let Err(err) = result {
                let action = load_error_to_action_with(&err, &env_display, generation, |msg| {
                    flag_failed(generation, request_id, post_id, flagged, msg)
                });
                send_action(&tx, action).await;
            }
        },
    );
}
