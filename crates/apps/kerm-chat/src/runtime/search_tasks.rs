//! Asynchronous global search, flagged-post loading, and ordered bookmark toggle task spawners.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use kerm_chat_core::{
    loader::{load_flagged_posts, load_search_posts, set_post_flagged},
    params::SetPostFlaggedParams,
};
use tokio::{sync::watch, task::JoinHandle};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{Action, QueryEffect, SearchAction};

/// Workspace, authenticated member, and target post for serialized bookmark writes.
pub(super) type BookmarkTaskKey = (Subdomain, Uuid, Uuid);

pub(super) struct BookmarkTask {
    handle: JoinHandle<()>,
    finished: watch::Receiver<()>,
}

struct PostListQueryJob {
    generation: u64,
    request_id: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    terms: Option<String>,
    pending_bookmarks: Vec<watch::Receiver<()>>,
}

fn pending_bookmark_writes(
    ctx: &RuntimeContext,
    subdomain: &Subdomain,
) -> Vec<watch::Receiver<()>> {
    ctx.bookmark_tasks
        .iter()
        .filter(|((sub, _, _), task)| sub == subdomain && !task.handle.is_finished())
        .map(|(_, task)| task.finished.clone())
        .collect()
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
            pending_bookmarks: Vec::new(),
        },
        QueryEffect::LoadFlaggedPosts(p) => {
            let pending_bookmarks = pending_bookmark_writes(ctx, &p.subdomain);
            PostListQueryJob {
                generation: p.generation,
                request_id: p.request_id,
                subdomain: p.subdomain,
                team_id: p.team_id,
                terms: None,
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
        for mut done in job.pending_bookmarks {
            drop(done.changed().await);
        }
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
    ctx.bookmark_tasks
        .retain(|_, task| !task.handle.is_finished());
    let key = (subdomain.clone(), user_id, post_id);
    let previous = ctx.bookmark_tasks.get(&key).map(|t| t.finished.clone());
    let (done_tx, finished) = watch::channel(());
    let tx = ctx.tx.clone();
    let env_display = ctx.env_display();
    let handle = tokio::spawn(async move {
        if let Some(mut previous) = previous {
            drop(previous.changed().await);
        }
        let result = set_post_flagged(&api, &subdomain, user_id, post_id, flagged).await;
        // Release the next queued bookmark mutation before forwarding any UI error action.
        drop(done_tx);
        if let Err(err) = result {
            let action = load_error_to_action_with(&err, &env_display, generation, |msg| {
                flag_failed(generation, request_id, post_id, flagged, msg)
            });
            send_action(&tx, action).await;
        }
    });
    ctx.bookmark_tasks
        .insert(key, BookmarkTask { handle, finished });
}
