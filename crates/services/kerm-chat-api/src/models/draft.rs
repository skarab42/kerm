//! Draft models for Infomaniak kChat server-synced composer drafts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::quirks::{empty_array_or_map, null_or_default, optional_uuid};

/// Server-synced channel or thread draft returned by kChat `/api/v4/.../drafts` endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Draft {
    /// Draft UUID (optional in case older/synthetic payloads omit it).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub id: Option<Uuid>,
    /// Author user UUID.
    pub user_id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Root post UUID for thread drafts, or `None` for channel drafts.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub root_id: Option<Uuid>,
    /// Draft markdown message body.
    #[serde(default, deserialize_with = "null_or_default")]
    pub message: String,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
    /// Last update timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub update_at: u64,
    /// Deletion timestamp in Unix milliseconds (`0` or `None` when active).
    #[serde(default)]
    pub delete_at: Option<u64>,
    /// Scheduled send timestamp in Unix milliseconds (`Some` for scheduled messages).
    #[serde(default)]
    pub scheduled_at: Option<u64>,
    /// Attached file IDs (handles PHP `null`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub file_ids: Vec<String>,
    /// Arbitrary draft properties (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
}

impl Draft {
    /// Returns `true` when this entry is an active, non-empty, unscheduled composer draft.
    #[must_use]
    pub fn is_active_draft(&self) -> bool {
        self.delete_at.is_none_or(|ts| ts == 0)
            && self.scheduled_at.is_none()
            && !self.message.trim().is_empty()
    }
}

/// Request payload for `POST /api/v4/drafts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpsertDraftRequest {
    /// Authenticated user UUID (required by kChat Laravel).
    pub user_id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Empty string `""` for channel drafts, or root post UUID string for thread drafts.
    pub root_id: String,
    /// Draft markdown message body.
    pub message: String,
    /// Attached file IDs.
    pub file_ids: Vec<String>,
    /// Arbitrary draft properties.
    pub props: BTreeMap<String, Value>,
}
