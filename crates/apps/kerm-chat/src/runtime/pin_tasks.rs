//! Asynchronous ordered post pin/unpin mutation task spawner and shared serialized write helper.

use std::hash::Hash;

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    loader::{LoadError, pin_post, unpin_post},
    sync::SerializedWriteQueue,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{Action, PostAction, params::SetPostPinnedParams};

/// Workspace and target post key for serialized pin/unpin writes.
pub(super) type PinTaskKey = (Subdomain, Uuid);

/// Spawns a serialized API write on `queue` keyed by `key`, forwarding `map_err` on failure.
pub(super) fn spawn_serialized_write<K, F, Fut, MapErr>(
    queue: &mut SerializedWriteQueue<K>,
    (api, tx, env_display): (&Option<ChatClient>, &mpsc::Sender<Action>, String),
    (key, generation): (K, u64),
    run: F,
    map_err: MapErr,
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
            if let Err(err) = result {
                let action = load_error_to_action_with(&err, &env_display, generation, map_err);
                send_action(&tx, action).await;
            }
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
        move |message| {
            let previous_pinned = !pinned;
            Action::Post(PostAction::SetPinnedFailed {
                generation,
                request_id,
                post_id,
                previous_pinned,
                message,
            })
        },
    );
}
