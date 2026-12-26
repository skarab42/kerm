//! Message priority, acknowledgement, and persistent-notification post models.

use serde::{Deserialize, Serialize, de, de::Deserializer};
use uuid::Uuid;

use crate::quirks::{null_or_default, optional_empty_array_or_object, php_bool};

/// Priority level attached to a kChat/Mattermost post.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub enum PostPriorityLevel {
    /// Standard message priority (wire value `""` or `"standard"`).
    #[default]
    #[serde(rename = "")]
    Standard,
    /// Important message priority (wire value `"important"`).
    #[serde(rename = "important")]
    Important,
    /// Urgent message priority (wire value `"urgent"`).
    #[serde(rename = "urgent")]
    Urgent,
}

impl PostPriorityLevel {
    /// Returns the canonical Mattermost/kChat wire string (`""`, `"important"`, or `"urgent"`).
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        const WIRE: [&str; 3] = ["", "important", "urgent"];
        WIRE[*self as usize]
    }

    /// Returns `true` when this priority level is [`Self::Standard`].
    #[must_use]
    pub const fn is_standard(self) -> bool {
        matches!(self, Self::Standard)
    }
}

impl<'de> Deserialize<'de> for PostPriorityLevel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "standard" => Ok(Self::Standard),
            "important" => Ok(Self::Important),
            "urgent" => Ok(Self::Urgent),
            other => Err(de::Error::unknown_variant(
                other,
                &["", "standard", "important", "urgent"],
            )),
        }
    }
}

/// Priority, acknowledgement request, and persistent-notification flags on a post.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostPriority {
    /// Priority level (`Standard`, `Important`, or `Urgent`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub priority: PostPriorityLevel,
    /// Whether recipients are asked to explicitly acknowledge the post.
    #[serde(default, deserialize_with = "php_bool")]
    pub requested_ack: bool,
    /// Whether urgent persistent notifications are enabled for recipients.
    #[serde(default, deserialize_with = "php_bool")]
    pub persistent_notifications: bool,
}

impl PostPriority {
    /// Returns `true` when priority is standard and neither optional flag is enabled.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.priority.is_standard() && !self.requested_ack && !self.persistent_notifications
    }

    /// Normalizes priority flags according to Mattermost invariants:
    /// - `Standard` clears both flags and returns `None`.
    /// - `Important` clears `persistent_notifications`.
    /// - `Urgent` preserves both `requested_ack` and `persistent_notifications`.
    #[must_use]
    pub const fn normalized(self) -> Option<Self> {
        match self.priority {
            PostPriorityLevel::Standard => None,
            PostPriorityLevel::Important => Some(Self {
                priority: PostPriorityLevel::Important,
                requested_ack: self.requested_ack,
                persistent_notifications: false,
            }),
            PostPriorityLevel::Urgent => Some(Self {
                priority: PostPriorityLevel::Urgent,
                requested_ack: self.requested_ack,
                persistent_notifications: self.persistent_notifications,
            }),
        }
    }
}

/// Deserializes an optional wire `priority` field (`PostMetadata.priority`, `Draft.priority`,
/// `ScheduledPost.priority`), tolerating omitted, `null`, empty PHP array `[]`, empty object `{}`,
/// and all-standard objects as `None` while rejecting non-empty arrays.
pub(crate) fn deserialize_optional_post_priority<'de, D>(
    deserializer: D,
) -> Result<Option<PostPriority>, D::Error>
where
    D: Deserializer<'de>,
{
    let parsed = optional_empty_array_or_object::<D, PostPriority>(deserializer)?;
    Ok(parsed.filter(|priority| !priority.is_empty()))
}

/// Individual user acknowledgement recorded on a post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostAcknowledgement {
    /// Acknowledging user UUID.
    pub user_id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Acknowledgement timestamp in Unix milliseconds (`0` when `null` or omitted).
    #[serde(default, deserialize_with = "null_or_default")]
    pub acknowledged_at: u64,
}

/// Optional `metadata` object serialized inside [`super::CreatePostRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreatePostMetadata {
    /// Message priority and optional acknowledgement/persistent-notification flags.
    pub priority: PostPriority,
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        CreatePostMetadata, PostAcknowledgement, PostPriority, PostPriorityLevel,
        deserialize_optional_post_priority,
    };

    #[derive(Debug, serde::Deserialize)]
    struct PriorityBox {
        #[serde(default, deserialize_with = "deserialize_optional_post_priority")]
        priority: Option<PostPriority>,
    }

    #[test]
    fn post_priority_level_deserializes_variants_and_rejects_unknown()
    -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::from_value::<PostPriorityLevel>(json!(""))?,
            PostPriorityLevel::Standard
        );
        assert_eq!(
            serde_json::from_value::<PostPriorityLevel>(json!("standard"))?,
            PostPriorityLevel::Standard
        );
        assert_eq!(
            serde_json::from_value::<PostPriorityLevel>(json!("IMPORTANT"))?,
            PostPriorityLevel::Important
        );
        assert_eq!(
            serde_json::from_value::<PostPriorityLevel>(json!(" urgent "))?,
            PostPriorityLevel::Urgent
        );
        assert!(serde_json::from_value::<PostPriorityLevel>(json!("critical")).is_err());

        assert!(PostPriorityLevel::Standard.is_standard());
        assert!(!PostPriorityLevel::Important.is_standard());
        assert!(!PostPriorityLevel::Urgent.is_standard());
        assert_eq!(PostPriorityLevel::Standard.as_str(), "");
        assert_eq!(PostPriorityLevel::Important.as_str(), "important");
        assert_eq!(PostPriorityLevel::Urgent.as_str(), "urgent");
        Ok(())
    }

    #[test]
    fn post_priority_normalizes_flags() {
        assert_eq!(
            PostPriority {
                priority: PostPriorityLevel::Standard,
                requested_ack: true,
                persistent_notifications: true,
            }
            .normalized(),
            None
        );
        assert_eq!(
            PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: true,
            }
            .normalized(),
            Some(PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );
        assert_eq!(
            PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            }
            .normalized(),
            Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            })
        );
    }

    #[test]
    fn post_priority_handles_php_quirks_and_rejects_non_empty_array()
    -> Result<(), serde_json::Error> {
        for raw in [
            json!({}),
            json!({ "priority": null }),
            json!({ "priority": [] }),
            json!({ "priority": {} }),
            json!({ "priority": { "priority": "", "requested_ack": false, "persistent_notifications": false } }),
            json!({ "priority": { "priority": null, "requested_ack": 0, "persistent_notifications": null } }),
        ] {
            let parsed: PriorityBox = serde_json::from_value(raw.clone())?;
            assert_eq!(parsed.priority, None, "raw={raw}");
        }

        let php_int_flags: PriorityBox = serde_json::from_value(json!({
            "priority": {
                "priority": "urgent",
                "requested_ack": 1,
                "persistent_notifications": 1
            }
        }))?;
        assert_eq!(
            php_int_flags.priority,
            Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            })
        );

        let non_empty_array: Result<PriorityBox, _> =
            serde_json::from_value(json!({ "priority": ["urgent"] }));
        assert!(non_empty_array.is_err());
        Ok(())
    }

    #[test]
    fn post_acknowledgement_and_create_metadata_serialize_and_deserialize()
    -> Result<(), serde_json::Error> {
        let user_id = Uuid::from_u128(1);
        let post_id = Uuid::from_u128(2);
        let ack_null_ts: PostAcknowledgement = serde_json::from_value(json!({
            "user_id": user_id,
            "post_id": post_id,
            "acknowledged_at": null
        }))?;
        assert_eq!(ack_null_ts.acknowledged_at, 0);

        let meta = CreatePostMetadata {
            priority: PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            },
        };
        let encoded = serde_json::to_value(&meta)?;
        assert_eq!(
            encoded,
            json!({
                "priority": {
                    "priority": "urgent",
                    "requested_ack": true,
                    "persistent_notifications": true
                }
            })
        );
        Ok(())
    }
}
