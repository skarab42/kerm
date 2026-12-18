//! Ordering and completion tracking for draft writes through the existing API tasks.

use std::time::Duration;

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::loader::{LoadError, delete_draft, upsert_draft};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
};
use uuid::Uuid;

use super::{RuntimeContext, effects::dispatch_effects, send_action, unauthorized_action};
use crate::{
    action::{
        Action, DraftDeleteFailure, PostAction,
        params::{DeleteDraftParams, UpsertDraftParams},
    },
    state::{AppState, DraftKey},
};

/// Workspace, authenticated member, and channel/thread draft.
pub(super) type DraftTaskKey = (Subdomain, Uuid, DraftKey);

pub(super) enum DraftWrite {
    Save(UpsertDraftParams),
    Delete(DeleteDraftParams),
}

impl DraftWrite {
    fn route(&self) -> (DraftTaskKey, u64, &'static str) {
        let (workspace, user_id, channel_id, root_id, generation, context) = match self {
            Self::Save(params) => (
                &params.subdomain,
                params.user_id,
                params.channel_id,
                params.root_id,
                params.generation,
                "failed to save draft",
            ),
            Self::Delete(params) => (
                &params.subdomain,
                params.user_id,
                params.channel_id,
                params.root_id,
                params.generation,
                "failed to delete draft",
            ),
        };
        (
            (workspace.clone(), user_id, (channel_id, root_id)),
            generation,
            context,
        )
    }

    async fn run(self, api: ChatClient) -> (Result<(), LoadError>, Option<Action>) {
        match self {
            Self::Save(params) => (
                upsert_draft(
                    &api,
                    &params.subdomain,
                    params.user_id,
                    (params.channel_id, params.root_id),
                    &params.message,
                )
                .await,
                None,
            ),
            Self::Delete(params) => {
                let result =
                    delete_draft(&api, &params.subdomain, (params.channel_id, params.root_id))
                        .await;
                let failure = result.is_err().then(|| {
                    Action::Post(PostAction::DraftDeleteFailed(Box::new(
                        DraftDeleteFailure {
                            generation: params.generation,
                            subdomain: params.subdomain,
                            user_id: params.user_id,
                            channel_id: params.channel_id,
                            root_id: params.root_id,
                            message: params.message,
                            update_at: params.update_at,
                        },
                    )))
                });
                (result, failure)
            }
        }
    }
}

pub(super) struct DraftTask {
    pub(super) handle: JoinHandle<()>,
    written: watch::Receiver<()>,
}

#[derive(Default)]
pub(super) struct PendingDraftWrites(Vec<(Subdomain, Uuid, watch::Receiver<()>)>);

impl PendingDraftWrites {
    pub(super) async fn wait_for_workspace(self, subdomain: &Subdomain, user_id: Uuid) {
        for (workspace, author, mut written) in self.0 {
            if &workspace == subdomain && author == user_id {
                // The sender closes when the HTTP request finishes, including on failure.
                drop(written.changed().await);
            }
        }
    }
}

async fn publish_draft_error(
    tx: &mpsc::Sender<Action>,
    err: &LoadError,
    (env_display, generation, context): (&str, u64, &'static str),
    failure_action: Option<Action>,
) {
    if let Some(action) = unauthorized_action(err, env_display, generation) {
        send_action(tx, action).await;
        return;
    }
    tracing::warn!(error = ?err.reason, "{context}");
    if let Some(action) = failure_action {
        send_action(tx, action).await;
    }
}

impl RuntimeContext {
    pub(super) fn pending_draft_writes(&self) -> PendingDraftWrites {
        PendingDraftWrites(
            self.draft_tasks
                .iter()
                .filter(|(_, task)| !task.handle.is_finished())
                .map(|((workspace, author, _), task)| {
                    (workspace.clone(), *author, task.written.clone())
                })
                .collect(),
        )
    }

    /// Each write waits on the previous HTTP result for its own draft.
    pub(super) fn spawn_draft_task(&mut self, write: DraftWrite) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let (key, generation, context) = write.route();
        self.draft_tasks
            .retain(|_, task| !task.handle.is_finished());
        let previous = self.draft_tasks.get(&key).map(|task| task.written.clone());
        let (finished, written) = watch::channel(());
        let tx = self.tx.clone();
        let env_display = self.env_display();
        let handle = tokio::spawn(async move {
            if let Some(mut previous) = previous {
                drop(previous.changed().await);
            }
            let (result, failure_action) = write.run(api).await;
            // Publishing a UI action cannot hold up another HTTP write.
            drop(finished);
            if let Err(err) = result {
                publish_draft_error(
                    &tx,
                    &err,
                    (&env_display, generation, context),
                    failure_action,
                )
                .await;
            }
        });
        self.draft_tasks.insert(key, DraftTask { handle, written });
    }
}

/// Closes the UI action queue and gives draft writes a bounded time to finish on shutdown.
pub(super) async fn flush_and_drain_drafts(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    receiver: mpsc::Receiver<Action>,
) {
    drop(receiver);
    let effects = crate::action::flush_active_drafts(state);
    dispatch_effects(None, ctx, state, effects);
    let handles = std::mem::take(&mut ctx.draft_tasks);
    if handles.is_empty() {
        return;
    }
    let drain = async {
        for task in handles.into_values() {
            if let Err(err) = task.handle.await {
                tracing::warn!(error = %err, "draft sync task failed during shutdown");
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(2), drain)
        .await
        .is_err()
    {
        tracing::warn!("timed out waiting for pending draft sync tasks on exit");
    }
}
