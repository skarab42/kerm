//! Asynchronous ordered post pin/unpin mutation task spawner and shared serialized write helper.

use std::{collections::HashSet, hash::Hash};

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    loader::{LoadError, load_pinned_posts, pin_post, unpin_post},
    sync::SerializedWriteQueue,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{
    Action, PostAction,
    params::{LoadPinnedPostsParams, SetPostPinnedParams},
};

/// Workspace and target post key for serialized pin/unpin writes.
pub(super) type PinTaskKey = (Subdomain, Uuid);

/// Spawns a serialized API write on `queue` keyed by `key`, forwarding `on_ok` on success and
/// `map_err` on failure.
pub(super) fn spawn_serialized_write<K, F, Fut, MapErr>(
    queue: &mut SerializedWriteQueue<K>,
    (api, tx, env_display): (&Option<ChatClient>, &mpsc::Sender<Action>, String),
    (key, generation): (K, u64),
    run: F,
    (on_ok, map_err): (Action, MapErr),
) where
    K: Eq + Hash + Send + 'static,
    F: FnOnce(ChatClient) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), LoadError>> + Send + 'static,
    MapErr: FnOnce(String) -> Action + Send + 'static,
{
    let Some(api) = api.clone() else {
        return;
    };
    let tx = tx.clone();
    queue.spawn(
        key,
        async move { run(api).await },
        move |result| async move {
            let action = match result {
                Ok(()) => on_ok,
                Err(err) => load_error_to_action_with(&err, &env_display, generation, map_err),
            };
            send_action(&tx, action).await;
        },
    );
}

/// Serializes pin/unpin toggles per `(subdomain, post_id)` so rapid `P` / `/pin`
/// requests reach the server in user intent order.
pub(super) fn spawn_set_post_pinned(ctx: &mut RuntimeContext, params: SetPostPinnedParams) {
    let SetPostPinnedParams {
        generation,
        request_id,
        subdomain,
        post_id,
        pinned,
    } = params;
    let key = (subdomain.clone(), post_id);
    let env_display = ctx.env_display();
    spawn_serialized_write(
        &mut ctx.pin_tasks,
        (&ctx.api, &ctx.tx, env_display),
        (key, generation),
        move |api| async move {
            if pinned {
                pin_post(&api, &subdomain, post_id).await
            } else {
                unpin_post(&api, &subdomain, post_id).await
            }
        },
        (
            Action::Post(PostAction::SetPinnedSucceeded {
                generation,
                request_id,
                post_id,
            }),
            move |message| {
                Action::Post(PostAction::SetPinnedFailed(
                    generation, request_id, post_id, message,
                ))
            },
        ),
    );
}

/// Fetches channel pinned posts after awaiting any in-flight pin/unpin writes for the same
/// workspace so newly pinned/unpinned posts are reflected accurately.
pub(super) fn spawn_load_pinned_posts(
    ctx: &RuntimeContext,
    params: LoadPinnedPostsParams,
    known_users: &HashSet<Uuid>,
) {
    let pending_pins = ctx
        .pin_tasks
        .barrier_matching(|(sub, _)| sub == &params.subdomain);
    let known = known_users.clone();
    ctx.spawn_api_action(move |api, env_display| async move {
        pending_pins.wait().await;
        let result = load_pinned_posts(&api, &params.subdomain, params.channel_id, &known).await;
        Some(match result {
            Ok((posts, users)) => Action::Post(PostAction::PinnedLoaded {
                generation: params.generation,
                request_id: params.request_id,
                channel_id: params.channel_id,
                posts,
                users,
            }),
            Err(err) => pinned_load_error(&err, &env_display, &params),
        })
    });
}

fn pinned_load_error(err: &LoadError, env_display: &str, params: &LoadPinnedPostsParams) -> Action {
    let (g, r, c) = (params.generation, params.request_id, params.channel_id);
    load_error_to_action_with(err, env_display, g, |m| {
        Action::Post(PostAction::PinnedFailed(g, r, c, m))
    })
}
