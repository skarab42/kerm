//! Scheduled post models for Infomaniak kChat `/api/v4/posts/schedule*` endpoints.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    models::post::{PostPriority, deserialize_optional_post_priority},
    quirks::{empty_array_or_map, null_or_default, optional_uuid},
};

/// Scheduled post returned by kChat `/api/v4/posts/schedule*` endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ScheduledPost {
    /// Scheduled post UUID.
    pub id: Uuid,
    /// Author user UUID.
    pub user_id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Root post UUID for thread replies, or `None` for top-level channel messages.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub root_id: Option<Uuid>,
    /// Markdown message body.
    #[serde(default, deserialize_with = "null_or_default")]
    pub message: String,
    /// Attached file IDs (handles PHP `null`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub file_ids: Vec<String>,
    /// Arbitrary post properties (handles PHP `[]` and `null`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(default, deserialize_with = "deserialize_optional_post_priority")]
    pub priority: Option<PostPriority>,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
    /// Last update timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub update_at: u64,
    /// Deletion timestamp in Unix milliseconds (`0` or `None` when active).
    #[serde(default)]
    pub delete_at: Option<u64>,
    /// Target delivery timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub scheduled_at: u64,
    /// Processing timestamp in Unix milliseconds (`0` when not yet processed).
    #[serde(default, deserialize_with = "null_or_default")]
    pub processed_at: u64,
    /// Delivery error code (empty when healthy).
    #[serde(default, deserialize_with = "null_or_default")]
    pub error_code: String,
}

/// Response envelope for `GET /api/v4/posts/scheduled/team/{team_id}?includeDirectChannels=true`.
///
/// kChat returns a JSON object keyed by team UUID and `"directChannels"`, where individual
/// buckets may be omitted or `null`, and an empty response may be serialized as `[]` by PHP.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct ScheduledPostsResponse {
    #[serde(deserialize_with = "empty_array_or_map")]
    buckets: BTreeMap<String, Option<Vec<ScheduledPost>>>,
}

impl ScheduledPostsResponse {
    /// Flattens all response buckets into a single list deduplicated by [`ScheduledPost::id`].
    #[must_use]
    pub fn into_posts(self) -> Vec<ScheduledPost> {
        let mut seen = HashSet::new();
        let mut posts = Vec::new();
        for bucket in self.buckets.into_values().flatten() {
            for post in bucket {
                if seen.insert(post.id) {
                    posts.push(post);
                }
            }
        }
        posts
    }
}

/// Request payload for `POST /api/v4/posts/schedule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreateScheduledPostRequest {
    /// Authenticated user UUID.
    pub user_id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Empty string `""` for top-level posts, or root post UUID string for thread replies.
    pub root_id: String,
    /// Markdown message body.
    pub message: String,
    /// Attached file IDs.
    pub file_ids: Vec<String>,
    /// Arbitrary post properties.
    pub props: BTreeMap<String, Value>,
    /// Target delivery timestamp in Unix milliseconds.
    pub scheduled_at: u64,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<PostPriority>,
}

/// Request payload for `PUT /api/v4/posts/schedule/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateScheduledPostRequest {
    /// Scheduled post UUID.
    pub id: Uuid,
    /// Authenticated user UUID.
    pub user_id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Empty string `""` for top-level posts, or root post UUID string for thread replies.
    pub root_id: String,
    /// Markdown message body.
    pub message: String,
    /// Attached file IDs.
    pub file_ids: Vec<String>,
    /// Arbitrary post properties.
    pub props: BTreeMap<String, Value>,
    /// Target delivery timestamp in Unix milliseconds.
    pub scheduled_at: u64,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<PostPriority>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use uuid::Uuid;

    use super::{CreateScheduledPostRequest, ScheduledPost, UpdateScheduledPostRequest};
    use crate::models::post::{PostPriority, PostPriorityLevel};

    fn base_scheduled_json(priority: Option<serde_json::Value>) -> serde_json::Value {
        let mut obj = json!({
            "id": Uuid::from_u128(10),
            "user_id": Uuid::from_u128(11),
            "channel_id": Uuid::from_u128(12),
            "message": "scheduled msg",
            "scheduled_at": 1_700_050_000_000_u64,
        });
        if let Some(p) = priority
            && let Some(map) = obj.as_object_mut()
        {
            map.insert("priority".to_owned(), p);
        }
        obj
    }

    #[test]
    fn scheduled_post_priority_handles_php_quirks_and_rejects_non_empty_array()
    -> Result<(), serde_json::Error> {
        for raw in [
            base_scheduled_json(None),
            base_scheduled_json(Some(json!(null))),
            base_scheduled_json(Some(json!([]))),
            base_scheduled_json(Some(json!({}))),
            base_scheduled_json(Some(json!({
                "priority": "",
                "requested_ack": false,
                "persistent_notifications": false
            }))),
            base_scheduled_json(Some(json!({
                "priority": null,
                "requested_ack": 0,
                "persistent_notifications": 0
            }))),
        ] {
            let post: ScheduledPost = serde_json::from_value(raw.clone())?;
            assert_eq!(post.priority, None, "raw={raw}");
        }

        let important: ScheduledPost = serde_json::from_value(base_scheduled_json(Some(json!({
            "priority": "important",
            "requested_ack": 1,
            "persistent_notifications": 0
        }))))?;
        assert_eq!(
            important.priority,
            Some(PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );

        let non_empty_array: Result<ScheduledPost, _> =
            serde_json::from_value(base_scheduled_json(Some(json!(["important"]))));
        assert!(non_empty_array.is_err());
        Ok(())
    }

    #[test]
    fn create_and_update_scheduled_requests_skip_none_priority_and_serialize_some()
    -> Result<(), serde_json::Error> {
        let urgent = PostPriority {
            priority: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        };

        let mut create_req = CreateScheduledPostRequest {
            user_id: Uuid::from_u128(1),
            channel_id: Uuid::from_u128(2),
            root_id: String::new(),
            message: "ship".to_owned(),
            file_ids: Vec::new(),
            props: BTreeMap::new(),
            scheduled_at: 1_700_050_000_000,
            priority: None,
        };
        assert!(serde_json::to_value(&create_req)?.get("priority").is_none());
        create_req.priority = Some(urgent.clone());
        assert_eq!(
            serde_json::to_value(&create_req)?.get("priority"),
            Some(&json!({
                "priority": "urgent",
                "requested_ack": true,
                "persistent_notifications": true
            }))
        );

        let mut update_req = UpdateScheduledPostRequest {
            id: Uuid::from_u128(3),
            user_id: Uuid::from_u128(1),
            channel_id: Uuid::from_u128(2),
            root_id: String::new(),
            message: "ship later".to_owned(),
            file_ids: Vec::new(),
            props: BTreeMap::new(),
            scheduled_at: 1_700_060_000_000,
            priority: None,
        };
        assert!(serde_json::to_value(&update_req)?.get("priority").is_none());
        update_req.priority = Some(urgent);
        assert_eq!(
            serde_json::to_value(&update_req)?.get("priority"),
            Some(&json!({
                "priority": "urgent",
                "requested_ack": true,
                "persistent_notifications": true
            }))
        );
        Ok(())
    }
}
