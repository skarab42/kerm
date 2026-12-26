//! Ordering and completion tracking for draft writes through the existing API tasks.

use std::time::Duration;

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    loader::{DraftUpsert, LoadError, delete_draft, upsert_draft},
    sync::WriteBarrier,
};
use tokio::sync::mpsc;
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
                    DraftUpsert {
                        user_id: params.user_id,
                        key: (params.channel_id, params.root_id),
                        message: &params.message,
                        priority: params.priority,
                    },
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
                            priority: params.priority,
                            update_at: params.update_at,
                        },
                    )))
                });
                (result, failure)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct PendingDraftWrites(WriteBarrier<(Subdomain, Uuid)>);

impl PendingDraftWrites {
    pub(super) async fn wait_for_workspace(self, subdomain: &Subdomain, user_id: Uuid) {
        self.wait_for_workspace_opt(subdomain, Some(user_id)).await;
    }

    pub(super) async fn wait_for_workspace_opt(self, subdomain: &Subdomain, user_id: Option<Uuid>) {
        self.0
            .wait_where(|(workspace, author)| {
                workspace == subdomain && user_id.is_none_or(|uid| *author == uid)
            })
            .await;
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
                .barrier_with(|(workspace, author, _)| (workspace.clone(), *author)),
        )
    }

    /// Each write waits on the previous HTTP result for its own draft.
    pub(super) fn spawn_draft_task(&mut self, write: DraftWrite) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let (key, generation, context) = write.route();
        let tx = self.tx.clone();
        let env_display = self.env_display();
        self.draft_tasks.spawn(
            key,
            write.run(api),
            move |(result, failure_action)| async move {
                if let Err(err) = result {
                    publish_draft_error(
                        &tx,
                        &err,
                        (&env_display, generation, context),
                        failure_action,
                    )
                    .await;
                }
            },
        );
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
    if !ctx
        .draft_tasks
        .drain_with_timeout(Duration::from_secs(2))
        .await
    {
        tracing::warn!("timed out waiting for pending draft sync tasks on exit");
    }
}
