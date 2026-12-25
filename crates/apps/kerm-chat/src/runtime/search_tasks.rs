//! Asynchronous global search, recent mentions, flagged-post loading, and ordered bookmark
//! toggle task spawners.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use kerm_chat_core::{
    loader::{
        SearchQueryParams, load_flagged_posts, load_search_files, load_search_posts,
        set_post_flagged,
    },
    sync::WriteBarrier,
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, pin_tasks::spawn_serialized_write};
use crate::action::{
    Action, QueryEffect, SearchAction,
    params::{SearchPostsParams, SetPostFlaggedParams},
};

/// Workspace, authenticated member, and target post for serialized bookmark writes.
pub(super) type BookmarkTaskKey = (Subdomain, Uuid, Uuid);

struct PostListQueryJob {
    generation: u64,
    request_id: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    query: PostListQueryKind,
    pending_bookmarks: WriteBarrier,
}

#[derive(Clone, Copy)]
enum PostSearchTarget {
    Messages,
    Mentions,
}

struct SearchQuerySpec {
    terms: String,
    page: u32,
    is_or_search: bool,
    time_zone_offset: Option<i32>,
}

enum PostListQueryKind {
    Search {
        spec: SearchQuerySpec,
        target: PostSearchTarget,
    },
    Files(SearchQuerySpec),
    Flagged {
        background: bool,
    },
}

#[derive(Clone, Copy)]
enum QueryFailureKind {
    Search(PostSearchTarget),
    Files,
    Flagged { background: bool },
}

fn search_job(
    p: SearchPostsParams,
    make_query: impl FnOnce(SearchQuerySpec) -> PostListQueryKind,
) -> PostListQueryJob {
    let spec = SearchQuerySpec {
        terms: p.terms,
        page: p.page,
        is_or_search: p.is_or_search,
        time_zone_offset: p.time_zone_offset,
    };
    PostListQueryJob {
        generation: p.generation,
        request_id: p.request_id,
        subdomain: p.subdomain,
        team_id: p.team_id,
        query: make_query(spec),
        pending_bookmarks: WriteBarrier::default(),
    }
}

pub(super) fn spawn_search_effect(
    ctx: &RuntimeContext,
    effect: QueryEffect,
    known_users: &HashSet<Uuid>,
) {
    let job = match effect {
        QueryEffect::SearchPosts(p) => search_job(p, |spec| PostListQueryKind::Search {
            spec,
            target: PostSearchTarget::Messages,
        }),
        QueryEffect::SearchMentions(p) => search_job(p, |spec| PostListQueryKind::Search {
            spec,
            target: PostSearchTarget::Mentions,
        }),
        QueryEffect::SearchFiles(p) => search_job(p, PostListQueryKind::Files),
        QueryEffect::LoadFlaggedPosts(p) => {
            let pending_bookmarks = ctx
                .bookmark_tasks
                .barrier_matching(|(sub, _, _)| sub == &p.subdomain);
            PostListQueryJob {
                generation: p.generation,
                request_id: p.request_id,
                subdomain: p.subdomain,
                team_id: p.team_id,
                query: PostListQueryKind::Flagged {
                    background: p.background,
                },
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
        Some(run_post_list_query(&api, &env_display, job, &known).await)
    });
}

async fn run_post_list_query(
    api: &kerm_chat_api::ChatClient,
    env_display: &str,
    job: PostListQueryJob,
    known: &HashSet<Uuid>,
) -> Action {
    let (generation, request_id) = (job.generation, job.request_id);
    let failure_kind = match job.query {
        PostListQueryKind::Search { target, .. } => QueryFailureKind::Search(target),
        PostListQueryKind::Files { .. } => QueryFailureKind::Files,
        PostListQueryKind::Flagged { background } => QueryFailureKind::Flagged { background },
    };
    match execute_post_list_query(api, job, known).await {
        Ok(action) => action,
        Err(err) => load_error_to_action_with(&err, env_display, generation, |message| {
            Action::Search(match failure_kind {
                QueryFailureKind::Search(PostSearchTarget::Messages) => {
                    SearchAction::SearchFailed {
                        generation,
                        request_id,
                        message,
                    }
                }
                QueryFailureKind::Search(PostSearchTarget::Mentions) => {
                    SearchAction::MentionsFailed {
                        generation,
                        request_id,
                        message,
                    }
                }
                QueryFailureKind::Files => SearchAction::FilesFailed {
                    generation,
                    request_id,
                    message,
                },
                QueryFailureKind::Flagged { background } => SearchAction::FlaggedFailed {
                    generation,
                    request_id,
                    message,
                    background,
                },
            })
        }),
    }
}

async fn execute_post_list_query(
    api: &kerm_chat_api::ChatClient,
    job: PostListQueryJob,
    known: &HashSet<Uuid>,
) -> Result<Action, kerm_chat_core::loader::LoadError> {
    job.pending_bookmarks.wait().await;
    let (generation, request_id) = (job.generation, job.request_id);
    match job.query {
        PostListQueryKind::Search { spec, target } => {
            let params = query_params(&spec);
            let (results, users) =
                load_search_posts(api, &job.subdomain, job.team_id, params, known).await?;
            Ok(build_post_search_action(
                target,
                (generation, request_id, spec.page),
                results,
                users,
            ))
        }
        PostListQueryKind::Files(spec) => {
            let params = query_params(&spec);
            let (results, users) =
                load_search_files(api, &job.subdomain, job.team_id, params, known).await?;
            Ok(Action::Search(SearchAction::FilesLoaded {
                generation,
                request_id,
                page: spec.page,
                results: Box::new(results),
                users,
            }))
        }
        PostListQueryKind::Flagged { background } => {
            let (posts, users) =
                load_flagged_posts(api, &job.subdomain, job.team_id, known).await?;
            Ok(Action::Search(SearchAction::FlaggedLoaded {
                generation,
                request_id,
                posts,
                users,
                background,
            }))
        }
    }
}

fn query_params(spec: &SearchQuerySpec) -> SearchQueryParams<'_> {
    let mut params = SearchQueryParams::new(&spec.terms);
    params.page = spec.page;
    params.is_or_search = spec.is_or_search;
    params.time_zone_offset = spec.time_zone_offset;
    params
}

fn build_post_search_action(
    target: PostSearchTarget,
    (generation, request_id, page): (u64, u64, u32),
    results: kerm_chat_api::PostSearchResults,
    users: Vec<kerm_chat_api::models::user::User>,
) -> Action {
    let action = match target {
        PostSearchTarget::Messages => SearchAction::SearchLoaded {
            generation,
            request_id,
            page,
            results: Box::new(results),
            users,
        },
        PostSearchTarget::Mentions => SearchAction::MentionsLoaded {
            generation,
            request_id,
            page,
            results: Box::new(results),
            users,
        },
    };
    Action::Search(action)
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
