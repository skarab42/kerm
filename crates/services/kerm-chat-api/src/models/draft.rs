//! Draft models for Infomaniak kChat server-synced composer drafts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    models::post::{PostPriority, deserialize_optional_post_priority},
    quirks::{empty_array_or_map, null_or_default, optional_uuid},
};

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
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(default, deserialize_with = "deserialize_optional_post_priority")]
    pub priority: Option<PostPriority>,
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
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<PostPriority>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use uuid::Uuid;

    use super::{Draft, UpsertDraftRequest};
    use crate::models::post::{PostPriority, PostPriorityLevel};

    fn base_draft_json(priority: Option<serde_json::Value>) -> serde_json::Value {
        let mut obj = json!({
            "user_id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "message": "hello draft",
        });
        if let Some(p) = priority
            && let Some(map) = obj.as_object_mut()
        {
            map.insert("priority".to_owned(), p);
        }
        obj
    }

    #[test]
    fn draft_priority_handles_php_quirks_and_rejects_non_empty_array()
    -> Result<(), serde_json::Error> {
        for raw in [
            base_draft_json(None),
            base_draft_json(Some(json!(null))),
            base_draft_json(Some(json!([]))),
            base_draft_json(Some(json!({}))),
            base_draft_json(Some(json!({
                "priority": "",
                "requested_ack": false,
                "persistent_notifications": false
            }))),
            base_draft_json(Some(json!({
                "priority": null,
                "requested_ack": 0,
                "persistent_notifications": null
            }))),
        ] {
            let draft: Draft = serde_json::from_value(raw.clone())?;
            assert_eq!(draft.priority, None, "raw={raw}");
        }

        let urgent: Draft = serde_json::from_value(base_draft_json(Some(json!({
            "priority": "urgent",
            "requested_ack": 1,
            "persistent_notifications": 1
        }))))?;
        assert_eq!(
            urgent.priority,
            Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            })
        );

        let non_empty_array: Result<Draft, _> =
            serde_json::from_value(base_draft_json(Some(json!(["urgent"]))));
        assert!(non_empty_array.is_err());
        Ok(())
    }

    #[test]
    fn textless_priority_only_draft_is_not_active() -> Result<(), serde_json::Error> {
        let draft: Draft = serde_json::from_value(json!({
            "user_id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "message": "   ",
            "priority": { "priority": "urgent", "requested_ack": true }
        }))?;
        assert!(draft.priority.is_some());
        assert!(!draft.is_active_draft());
        Ok(())
    }

    #[test]
    fn upsert_draft_request_skips_none_priority_and_serializes_some()
    -> Result<(), serde_json::Error> {
        let mut req = UpsertDraftRequest {
            user_id: Uuid::from_u128(1),
            channel_id: Uuid::from_u128(2),
            root_id: String::new(),
            message: "hello".to_owned(),
            file_ids: Vec::new(),
            props: BTreeMap::new(),
            priority: None,
        };
        let encoded_none = serde_json::to_value(&req)?;
        assert!(encoded_none.get("priority").is_none());

        req.priority = Some(PostPriority {
            priority: PostPriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: false,
        });
        let encoded_some = serde_json::to_value(&req)?;
        assert_eq!(
            encoded_some.get("priority"),
            Some(&json!({
                "priority": "important",
                "requested_ack": true,
                "persistent_notifications": false
            }))
        );
        Ok(())
    }
}
