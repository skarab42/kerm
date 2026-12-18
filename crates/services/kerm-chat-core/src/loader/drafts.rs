//! Asynchronous kChat draft loaders and mutation helpers.

use std::collections::BTreeMap;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::draft::{Draft, UpsertDraftRequest},
};
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::domain::DraftKey;

/// Fetches active team drafts, gracefully falling back to an empty list on error so workspace
/// bootstrap is never blocked by draft API failures.
pub async fn load_drafts(api: &ChatClient, subdomain: &Subdomain, team_id: Uuid) -> Vec<Draft> {
    match api.list_drafts(subdomain, team_id).await {
        Ok(drafts) => drafts,
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                %team_id,
                error = ?err,
                "failed to load drafts; continuing without initial drafts"
            );
            Vec::new()
        }
    }
}

/// Upserts a channel or thread draft (`POST /api/v4/drafts`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn upsert_draft(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    key: DraftKey,
    message: &str,
) -> Result<(), LoadError> {
    let (channel_id, root_id) = key;
    let body = UpsertDraftRequest {
        user_id,
        channel_id,
        root_id: root_id.map_or_else(String::new, |id| id.to_string()),
        message: message.to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
    };
    api.upsert_draft(subdomain, &body)
        .await
        .map_err(|err| log_and_format_error("upsert_draft", &err))?;
    Ok(())
}

/// Deletes a channel or thread draft (`DELETE /api/v4/users/me/channels/:id/drafts[?root_id=]`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn delete_draft(
    api: &ChatClient,
    subdomain: &Subdomain,
    key: DraftKey,
) -> Result<(), LoadError> {
    let (channel_id, root_id) = key;
    api.delete_draft(subdomain, channel_id, root_id)
        .await
        .map_err(|err| log_and_format_error("delete_draft", &err))
}
