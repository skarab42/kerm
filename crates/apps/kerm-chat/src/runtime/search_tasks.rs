//! Asynchronous global search, flagged-post loading, and ordered bookmark toggle task spawners.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use kerm_chat_core::{
    loader::{SearchQueryParams, load_flagged_posts, load_search_posts, set_post_flagged},
    sync::WriteBarrier,
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, pin_tasks::spawn_serialized_write};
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
            Some(terms) => load_search_posts(
                &api,
                &job.subdomain,
                job.team_id,
                SearchQueryParams::new(terms),
                &known,
            )
            .await
            .map(|(results, users)| (results.into_post_list(), users)),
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

/// Serializes bookmark toggles per `(subdomain, user_id, post_id)` so rapid save/unsave
/// requests reach the server in user intent order.
pub(super) fn spawn_set_post_flagged(ctx: &mut RuntimeContext, p: SetPostFlaggedParams) {
    let key = (p.subdomain.clone(), p.user_id, p.post_id);
    let env_display = ctx.env_display();
    let (generation, request_id, post_id) = (p.generation, p.request_id, p.post_id);
    spawn_serialized_write(
        &mut ctx.bookmark_tasks,
        (&ctx.api, &ctx.tx, env_display),
        (key, generation),
        move |api| async move {
            set_post_flagged(&api, &p.subdomain, p.user_id, p.post_id, p.flagged).await
        },
        (
            Action::Search(SearchAction::SetFlaggedSucceeded {
                generation,
                request_id,
                post_id,
            }),
            move |msg| {
                Action::Search(SearchAction::SetFlaggedFailed(
                    generation, request_id, post_id, msg,
                ))
            },
        ),
    );
}
