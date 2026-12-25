//! Channel member role update, linked group, and pending guest invitation models.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::quirks::{null_or_default, optional_non_empty_string, php_bool};

/// Request body for `PUT /api/v4/channels/:channelId/members/:userId/schemeRoles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UpdateSchemeRolesRequest {
    /// Whether the member has the standard channel user scheme role.
    pub scheme_user: bool,
    /// Whether the member has the channel administrator scheme role.
    pub scheme_admin: bool,
}

/// User group linked to a channel returned by `GET /api/v4/channels/:channelId/groups`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChannelGroup {
    /// Group identifier (UUID or opaque string ID).
    pub id: String,
    /// Group mention slug (without leading `@`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub name: String,
    /// Human-readable group display name.
    #[serde(default, deserialize_with = "null_or_default")]
    pub display_name: String,
    /// Optional group description.
    #[serde(default, deserialize_with = "null_or_default")]
    pub description: String,
    /// Number of members in the group.
    #[serde(default, deserialize_with = "null_or_default")]
    pub member_count: u64,
    /// Whether the group can be `@`-mentioned in channels.
    #[serde(default, deserialize_with = "php_bool")]
    pub allow_reference: bool,
}

/// Tolerant decoder for `GET /api/v4/channels/:channelId/groups`, accepting either Infomaniak's
/// direct JSON array `[ChannelGroup, ...]` or standard Mattermost's wrapped object
/// `{"groups": [ChannelGroup, ...], "total_group_count": ...}`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum ChannelGroupsResponse {
    List(Vec<ChannelGroup>),
    Wrapped {
        #[serde(default, deserialize_with = "null_or_default")]
        groups: Vec<ChannelGroup>,
    },
}

impl ChannelGroupsResponse {
    pub(crate) fn into_groups(self) -> Vec<ChannelGroup> {
        match self {
            Self::List(groups) | Self::Wrapped { groups } => groups,
        }
    }
}

/// Pending external guest email invitation returned by
/// `GET /api/v4/channels/:channelId/members/pending_guest`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PendingGuestInvite {
    /// Invitation identifier (passed as `{ "id": ... }` to `DELETE /api/v4/teams/invites/email`).
    pub id: String,
    /// Invited guest email address.
    #[serde(default, deserialize_with = "null_or_default")]
    pub email: String,
    /// Optional invited guest first name.
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub first_name: Option<String>,
    /// Optional invited guest last name.
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub last_name: Option<String>,
    /// Optional ISO-8601 / string creation timestamp when provided by kChat.
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub created_at: Option<String>,
    /// Optional Unix millisecond creation timestamp (`0` when omitted or null).
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
    /// Channel UUIDs associated with the pending guest invitation.
    #[serde(default, deserialize_with = "null_or_default")]
    pub channels: Vec<Uuid>,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        ChannelGroup, ChannelGroupsResponse, PendingGuestInvite, UpdateSchemeRolesRequest,
    };

    #[test]
    fn update_scheme_roles_request_serializes_expected_keys() -> Result<(), serde_json::Error> {
        let promote = UpdateSchemeRolesRequest {
            scheme_user: true,
            scheme_admin: true,
        };
        assert_eq!(
            serde_json::to_value(promote)?,
            serde_json::json!({ "scheme_user": true, "scheme_admin": true })
        );

        let demote = UpdateSchemeRolesRequest {
            scheme_user: true,
            scheme_admin: false,
        };
        assert_eq!(
            serde_json::to_value(demote)?,
            serde_json::json!({ "scheme_user": true, "scheme_admin": false })
        );
        Ok(())
    }

    #[test]
    fn channel_groups_response_decodes_bare_array_and_wrapped_object()
    -> Result<(), serde_json::Error> {
        let bare_json = r#"[{
            "id": "grp-01",
            "name": "platform",
            "display_name": "Platform Team",
            "description": "Core infra",
            "member_count": 12,
            "allow_reference": 1
        }]"#;
        let bare: ChannelGroupsResponse = serde_json::from_str(bare_json)?;
        assert_eq!(
            bare.into_groups(),
            vec![ChannelGroup {
                id: "grp-01".to_owned(),
                name: "platform".to_owned(),
                display_name: "Platform Team".to_owned(),
                description: "Core infra".to_owned(),
                member_count: 12,
                allow_reference: true,
            }]
        );

        let wrapped_json = r#"{
            "groups": [{
                "id": "550e8400-e29b-41d4-a716-446655440000",
                "name": null,
                "display_name": "Design",
                "description": null,
                "member_count": null,
                "allow_reference": 0
            }],
            "total_group_count": 1
        }"#;
        let wrapped: ChannelGroupsResponse = serde_json::from_str(wrapped_json)?;
        assert_eq!(
            wrapped.into_groups(),
            vec![ChannelGroup {
                id: "550e8400-e29b-41d4-a716-446655440000".to_owned(),
                name: String::new(),
                display_name: "Design".to_owned(),
                description: String::new(),
                member_count: 0,
                allow_reference: false,
            }]
        );

        let null_wrapped: ChannelGroupsResponse =
            serde_json::from_str(r#"{"groups":null,"total_group_count":0}"#)?;
        assert_eq!(null_wrapped.into_groups(), []);
        Ok(())
    }

    #[test]
    fn pending_guest_invite_deserializes_full_and_minimal_payloads() -> Result<(), serde_json::Error>
    {
        let ch_id = Uuid::from_u128(90);
        let full_json = format!(
            r#"{{
                "id": "inv-123",
                "email": "guest@example.com",
                "first_name": "Alex",
                "last_name": "Doe",
                "created_at": "2026-04-01T10:00:00Z",
                "create_at": 1775037600000,
                "channels": ["{ch_id}"]
            }}"#
        );
        let full: PendingGuestInvite = serde_json::from_str(&full_json)?;
        assert_eq!(
            full,
            PendingGuestInvite {
                id: "inv-123".to_owned(),
                email: "guest@example.com".to_owned(),
                first_name: Some("Alex".to_owned()),
                last_name: Some("Doe".to_owned()),
                created_at: Some("2026-04-01T10:00:00Z".to_owned()),
                create_at: 1_775_037_600_000,
                channels: vec![ch_id],
            }
        );

        let minimal: PendingGuestInvite = serde_json::from_str(
            r#"{"id":"inv-456","email":null,"first_name":"","last_name":null,"created_at":"   ","create_at":null,"channels":null}"#,
        )?;
        assert_eq!(
            minimal,
            PendingGuestInvite {
                id: "inv-456".to_owned(),
                email: String::new(),
                first_name: None,
                last_name: None,
                created_at: None,
                create_at: 0,
                channels: Vec::new(),
            }
        );
        Ok(())
    }
}
