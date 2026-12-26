//! Asynchronous kChat draft loaders and mutation helpers.

use std::collections::BTreeMap;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        draft::{Draft, UpsertDraftRequest},
        post::PostPriority,
    },
};
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::{domain::DraftKey, messages::normalize_scoped_priority};

/// Payload for [`upsert_draft`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftUpsert<'a> {
    /// Authenticated author user UUID.
    pub user_id: Uuid,
    /// Composite `(channel_id, root_id)` draft key.
    pub key: DraftKey,
    /// Draft markdown message body.
    pub message: &'a str,
    /// Optional message priority (normalized; omitted for thread drafts).
    pub priority: Option<PostPriority>,
}

/// Fetches active team drafts (`GET /api/v4/users/me/teams/:team_id/drafts`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_drafts(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> Result<Vec<Draft>, LoadError> {
    match api.list_drafts(subdomain, team_id).await {
        Ok(drafts) => Ok(drafts),
        Err(err) => Err(log_and_format_error("load_drafts", &err)),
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
    draft: DraftUpsert<'_>,
) -> Result<(), LoadError> {
    let (channel_id, root_id) = draft.key;
    let priority = normalize_scoped_priority(root_id, draft.priority);
    let body = UpsertDraftRequest {
        user_id: draft.user_id,
        channel_id,
        root_id: root_id.map_or_else(String::new, |id| id.to_string()),
        message: draft.message.to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority,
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

#[cfg(test)]
mod tests {
    use kerm_chat_api::{PostPriority, PostPriorityLevel};
    use uuid::Uuid;

    use super::{DraftUpsert, upsert_draft};
    use crate::loader::tests::{http_json_response, spawn_mock_api};

    #[tokio::test]
    async fn upsert_draft_normalizes_channel_priority_and_omits_thread_priority()
    -> Result<(), Box<dyn std::error::Error>> {
        let uid = Uuid::from_u128(1);
        let ch = Uuid::from_u128(2);
        let root = Uuid::from_u128(3);
        let ok = http_json_response(
            "200 OK",
            &format!(r#"{{"user_id":"{uid}","channel_id":"{ch}","message":"hi"}}"#),
        );
        let mock = spawn_mock_api(vec![ok.clone(), ok])?;

        // Channel draft: Important with invalid persistent_notifications=true gets normalized.
        upsert_draft(
            &mock.api,
            &mock.sub,
            DraftUpsert {
                user_id: uid,
                key: (ch, None),
                message: "important draft",
                priority: Some(PostPriority {
                    priority: PostPriorityLevel::Important,
                    requested_ack: true,
                    persistent_notifications: true,
                }),
            },
        )
        .await?;
        let channel_req = mock.recorded.recv()?;
        assert!(channel_req.contains(
            r#""priority":{"priority":"important","requested_ack":true,"persistent_notifications":false}"#
        ));

        // Thread draft: priority is omitted regardless of input.
        upsert_draft(
            &mock.api,
            &mock.sub,
            DraftUpsert {
                user_id: uid,
                key: (ch, Some(root)),
                message: "thread draft",
                priority: Some(PostPriority {
                    priority: PostPriorityLevel::Urgent,
                    requested_ack: true,
                    persistent_notifications: true,
                }),
            },
        )
        .await?;
        let thread_req = mock.recorded.recv()?;
        assert!(!thread_req.contains(r#""priority""#));
        Ok(())
    }
}
