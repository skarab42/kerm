//! Asynchronous global search, flagged-post loading, and bookmark toggle task spawners.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with};
use crate::{
    action::{Action, QueryEffect, SearchAction, SetPostFlaggedParams},
    loader::{load_flagged_posts, load_search_posts, set_post_flagged},
};

struct PostListQueryJob {
    generation: u64,
    request_id: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    terms: Option<String>,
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
        },
        QueryEffect::LoadFlaggedPosts(p) => PostListQueryJob {
            generation: p.generation,
            request_id: p.request_id,
            subdomain: p.subdomain,
            team_id: p.team_id,
            terms: None,
        },
        _ => return,
    };
    spawn_post_list_query(ctx, job, known_users);
}

fn spawn_post_list_query(ctx: &RuntimeContext, job: PostListQueryJob, known_users: &HashSet<Uuid>) {
    let known = known_users.clone();
    ctx.spawn_api_action(move |api, env_display| async move {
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
            }),
            Err(err) => load_error_to_action_with(err, &env_display, generation, |message| {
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
                    })
                }
            }),
        };
        Some(action)
    });
}

const fn flag_failed(
    generation: u64,
    post_id: Uuid,
    attempted_flagged: bool,
    message: String,
) -> Action {
    Action::Search(SearchAction::SetFlaggedFailed {
        generation,
        post_id,
        attempted_flagged,
        message,
    })
}

pub(super) fn spawn_set_post_flagged(ctx: &RuntimeContext, params: SetPostFlaggedParams) {
    let SetPostFlaggedParams {
        generation,
        subdomain,
        user_id,
        post_id,
        flagged,
    } = params;
    ctx.spawn_api_action(move |api, env_display| async move {
        match set_post_flagged(&api, &subdomain, user_id, post_id, flagged).await {
            Ok(()) => None,
            Err(err) => Some(load_error_to_action_with(
                err,
                &env_display,
                generation,
                |msg| flag_failed(generation, post_id, flagged, msg),
            )),
        }
    });
}
