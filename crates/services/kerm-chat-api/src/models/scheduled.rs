//! Scheduled post models for Infomaniak kChat `/api/v4/posts/schedule*` endpoints.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::quirks::{empty_array_or_map, null_or_default, optional_uuid};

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
}
