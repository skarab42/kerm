//! Asynchronous kChat scheduled-post loaders and mutation helpers.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        post::{CreatePostRequest, Post, PostPriority},
        scheduled::{CreateScheduledPostRequest, ScheduledPost, UpdateScheduledPostRequest},
    },
};
use uuid::Uuid;

use super::{LoadError, errors::call_api};
use crate::messages::normalize_scoped_priority;

/// Mutation operation targeting a scheduled post in kChat.
#[derive(Debug)]
pub enum ScheduledPostMutation {
    /// Create a new scheduled post (`POST /api/v4/posts/schedule`).
    Create(CreateScheduledPostRequest),
    /// Update an existing scheduled post (`PUT /api/v4/posts/schedule/{id}`).
    Update {
        /// Scheduled post UUID.
        id: Uuid,
        /// Updated request payload.
        request: UpdateScheduledPostRequest,
    },
    /// Delete/cancel an existing scheduled post (`DELETE /api/v4/posts/schedule/{id}`).
    Delete(Uuid),
}

/// Outcome of [`apply_scheduled_post_mutation`].
#[derive(Debug)]
pub enum ScheduledPostOutcome {
    /// Server-confirmed scheduled post from create or update.
    Saved(ScheduledPost),
    /// Confirmed deletion of the scheduled post ID.
    Deleted(Uuid),
}

/// Outcome of [`send_scheduled_post_now`].
#[derive(Debug)]
pub struct SendScheduledNowOutcome {
    /// Immediately published post returned by `POST /api/v4/posts`.
    pub post: Post,
    /// `true` when the follow-up `DELETE /api/v4/posts/schedule/{id}` failed so the caller can
    /// warn the user and keep the schedule entry actionable for retry.
    pub delete_failed: bool,
}

/// Fetches scheduled posts for `team_id` (including direct channels).
///
/// # Errors
///
/// Returns [`LoadError`] on transport, HTTP, or decoding failure.
pub async fn load_scheduled_posts(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> Result<Vec<ScheduledPost>, LoadError> {
    let request = api.list_scheduled_posts(subdomain, team_id);
    call_api("list_scheduled_posts", request).await
}

/// Executes a scheduled-post create, update, or delete mutation.
///
/// # Errors
///
/// Returns [`LoadError`] (preserving [`super::LoadErrorKind::Forbidden`] on HTTP `403`).
pub async fn apply_scheduled_post_mutation(
    api: &ChatClient,
    subdomain: &Subdomain,
    mutation: ScheduledPostMutation,
) -> Result<ScheduledPostOutcome, LoadError> {
    match mutation {
        ScheduledPostMutation::Create(mut req) => {
            req.priority = normalize_scheduled_priority(&req.root_id, req.priority);
            call_api(
                "create_scheduled_post",
                api.create_scheduled_post(subdomain, &req),
            )
            .await
            .map(ScheduledPostOutcome::Saved)
        }
        ScheduledPostMutation::Update { id, mut request } => {
            request.priority = normalize_scheduled_priority(&request.root_id, request.priority);
            call_api(
                "update_scheduled_post",
                api.update_scheduled_post(subdomain, id, &request),
            )
            .await
            .map(ScheduledPostOutcome::Saved)
        }
        ScheduledPostMutation::Delete(id) => call_api(
            "delete_scheduled_post",
            api.delete_scheduled_post(subdomain, id),
        )
        .await
        .map(|()| ScheduledPostOutcome::Deleted(id)),
    }
}

fn normalize_scheduled_priority(
    root_id: &str,
    priority: Option<PostPriority>,
) -> Option<PostPriority> {
    let scope = (!root_id.trim().is_empty()).then_some(Uuid::nil());
    normalize_scoped_priority(scope, priority)
}

/// Immediately publishes a scheduled post (`POST /api/v4/posts`) and deletes its scheduled entry.
///
/// # Errors
///
/// Returns [`LoadError`] if creating the post fails. If deleting the scheduled entry fails after
/// the post was already published, the warning is logged and [`SendScheduledNowOutcome`] is
/// returned with `delete_failed: true`.
pub async fn send_scheduled_post_now(
    api: &ChatClient,
    subdomain: &Subdomain,
    scheduled_id: Uuid,
    body: &CreatePostRequest,
) -> Result<SendScheduledNowOutcome, LoadError> {
    let post = call_api("send_scheduled_now", api.create_post(subdomain, body)).await?;
    let delete_failed = if let Err(err) = api.delete_scheduled_post(subdomain, scheduled_id).await {
        tracing::warn!(
            subdomain = %subdomain,
            %scheduled_id,
            post_id = %post.id,
            error = ?err,
            "published scheduled post immediately but failed to remove schedule entry"
        );
        true
    } else {
        false
    };
    Ok(SendScheduledNowOutcome {
        post,
        delete_failed,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use kerm_chat_api::{
        CreateScheduledPostRequest, PostPriority, PostPriorityLevel, UpdateScheduledPostRequest,
    };
    use uuid::Uuid;

    use super::{ScheduledPostMutation, apply_scheduled_post_mutation};
    use crate::loader::tests::{http_json_response, spawn_mock_api};

    fn scheduled_ok_response(id: Uuid, uid: Uuid, ch: Uuid) -> String {
        http_json_response(
            "200 OK",
            &format!(
                r#"{{"id":"{id}","user_id":"{uid}","channel_id":"{ch}","message":"m","scheduled_at":1700050000000}}"#
            ),
        )
    }

    fn all_flags(priority: PostPriorityLevel) -> PostPriority {
        PostPriority {
            priority,
            requested_ack: true,
            persistent_notifications: true,
        }
    }

    #[tokio::test]
    async fn create_scheduled_mutation_normalizes_channel_priority_and_strips_thread()
    -> Result<(), Box<dyn std::error::Error>> {
        let (id, uid, ch, root) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let ok = scheduled_ok_response(id, uid, ch);
        let mock = spawn_mock_api(vec![ok.clone(), ok.clone(), ok])?;
        let make = |root_id: String, level| CreateScheduledPostRequest {
            user_id: uid,
            channel_id: ch,
            root_id,
            message: "ship".to_owned(),
            file_ids: Vec::new(),
            props: BTreeMap::new(),
            scheduled_at: 1_700_050_000_000,
            priority: Some(all_flags(level)),
        };

        for (root_id, level, expect_normalized) in [
            (String::new(), PostPriorityLevel::Important, true),
            (String::new(), PostPriorityLevel::Standard, false),
            (root.to_string(), PostPriorityLevel::Urgent, false),
        ] {
            apply_scheduled_post_mutation(
                &mock.api,
                &mock.sub,
                ScheduledPostMutation::Create(make(root_id, level)),
            )
            .await?;
            let wire = mock.recorded.recv()?;
            if expect_normalized {
                assert!(wire.contains(
                    r#""priority":{"priority":"important","requested_ack":true,"persistent_notifications":false}"#
                ));
            } else {
                assert!(!wire.contains(r#""priority""#));
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn update_scheduled_mutation_normalizes_channel_priority_and_strips_thread()
    -> Result<(), Box<dyn std::error::Error>> {
        let (id, uid, ch, root) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
            Uuid::from_u128(13),
        );
        let ok = scheduled_ok_response(id, uid, ch);
        let mock = spawn_mock_api(vec![ok.clone(), ok])?;
        let make = |root_id: String, level| UpdateScheduledPostRequest {
            id,
            user_id: uid,
            channel_id: ch,
            root_id,
            message: "ship later".to_owned(),
            file_ids: Vec::new(),
            props: BTreeMap::new(),
            scheduled_at: 1_700_060_000_000,
            priority: Some(all_flags(level)),
        };

        apply_scheduled_post_mutation(
            &mock.api,
            &mock.sub,
            ScheduledPostMutation::Update {
                id,
                request: make(String::new(), PostPriorityLevel::Important),
            },
        )
        .await?;
        assert!(mock.recorded.recv()?.contains(
            r#""priority":{"priority":"important","requested_ack":true,"persistent_notifications":false}"#
        ));

        apply_scheduled_post_mutation(
            &mock.api,
            &mock.sub,
            ScheduledPostMutation::Update {
                id,
                request: make(root.to_string(), PostPriorityLevel::Urgent),
            },
        )
        .await?;
        assert!(!mock.recorded.recv()?.contains(r#""priority""#));
        Ok(())
    }
}
