//! Ordering and completion tracking for draft writes through the existing API tasks.

use kerm_chat_api::{ChatClient, Subdomain};
use tokio::{sync::watch, task::JoinHandle};
use uuid::Uuid;

use super::RuntimeContext;
use crate::{
    action::{DeleteDraftParams, UpsertDraftParams},
    loader::{LoadError, delete_draft, upsert_draft},
    state::DraftKey,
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

    async fn run(self, api: ChatClient) -> Result<(), LoadError> {
        match self {
            Self::Save(params) => upsert_draft(&api, &params).await,
            Self::Delete(params) => delete_draft(&api, &params).await,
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
        let (key, generation, context) = write.route();
        self.draft_tasks
            .retain(|_, task| !task.handle.is_finished());
        let previous = self.draft_tasks.get(&key).map(|task| task.written.clone());
        let (finished, written) = watch::channel(());
        let handle = self.spawn_api_unit_handle(generation, context, move |api| async move {
            if let Some(mut previous) = previous {
                drop(previous.changed().await);
            }
            let result = write.run(api).await;
            // Publishing an auth error to the UI cannot hold up another HTTP write.
            drop(finished);
            result
        });
        if let Some(handle) = handle {
            self.draft_tasks.insert(key, DraftTask { handle, written });
        }
    }
}
