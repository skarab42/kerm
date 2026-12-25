//! Channel lifecycle request models and tolerant search response decoder.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Channel, ChannelType};
use crate::quirks::null_or_default;

/// Request body for `POST /api/v4/channels`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreateChannelRequest {
    /// Parent team UUID.
    pub team_id: Uuid,
    /// URL slug name (`[a-z0-9_-]`, 1..=64 chars).
    pub name: String,
    /// Human-readable channel display name.
    pub display_name: String,
    /// Optional channel purpose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Optional channel header/topic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Channel kind (`ChannelType::Public` `"O"` or `ChannelType::Private` `"P"`).
    #[serde(rename = "type")]
    pub kind: ChannelType,
}

/// Request body for `PUT /api/v4/channels/:channelId/patch`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PatchChannelRequest {
    /// Optional updated URL slug name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optional updated display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Optional updated channel purpose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Optional updated channel header/topic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
}

impl PatchChannelRequest {
    /// Returns `true` when no fields are set to be updated.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.display_name.is_none()
            && self.purpose.is_none()
            && self.header.is_none()
    }
}

/// Request body for `POST /api/v4/channels/search`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SearchChannelsRequest {
    /// Search term matched against channel name, display name, and purpose.
    pub term: String,
    /// Optional team UUID scope filter.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_ids: Vec<Uuid>,
    /// Optional filter for public channels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
    /// Optional filter for private channels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
    /// Optional filter for archived/deleted channels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
    /// Optional 0-based page index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Optional page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_page: Option<u32>,
}

/// Request body for `PUT /api/v4/channels/:channelId/privacy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UpdateChannelPrivacyRequest {
    /// Target channel privacy (`ChannelType::Public` `"O"` or `ChannelType::Private` `"P"`).
    pub privacy: ChannelType,
}

/// Request body for `POST /api/v4/channels/:channelId/convert_to_channel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConvertGroupMessageRequest {
    /// Group message channel UUID to convert.
    pub channel_id: Uuid,
    /// Target team UUID where the new private channel will live.
    pub team_id: Uuid,
    /// Human-readable display name for the resulting private channel.
    pub display_name: String,
    /// URL slug name (`[a-z0-9_-]`, 1..=64 chars) for the resulting private channel.
    pub name: String,
}

/// Tolerant decoder for `POST /api/v4/channels/search`, accepting either a bare JSON array
/// `[Channel, ...]` or a wrapped object `{"channels": [Channel, ...]}`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum SearchChannelsResponse {
    List(Vec<Channel>),
    Wrapped {
        #[serde(default, deserialize_with = "null_or_default")]
        channels: Vec<Channel>,
    },
}

impl SearchChannelsResponse {
    pub(crate) fn into_channels(self) -> Vec<Channel> {
        match self {
            Self::List(channels) | Self::Wrapped { channels } => channels,
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        ConvertGroupMessageRequest, CreateChannelRequest, PatchChannelRequest,
        SearchChannelsRequest, SearchChannelsResponse, UpdateChannelPrivacyRequest,
    };
    use crate::models::channel::{Channel, ChannelType};

    #[test]
    fn channel_type_serializes_to_single_letter_wire_codes() -> Result<(), serde_json::Error> {
        assert_eq!(serde_json::to_string(&ChannelType::Public)?, r#""O""#);
        assert_eq!(serde_json::to_string(&ChannelType::Private)?, r#""P""#);
        assert_eq!(serde_json::to_string(&ChannelType::Direct)?, r#""D""#);
        assert_eq!(serde_json::to_string(&ChannelType::Group)?, r#""G""#);
        Ok(())
    }

    #[test]
    fn create_channel_request_serializes_type_and_skips_none_fields()
    -> Result<(), serde_json::Error> {
        let team_id = Uuid::from_u128(7);
        let minimal = CreateChannelRequest {
            team_id,
            name: "infra".to_owned(),
            display_name: "Infra".to_owned(),
            purpose: None,
            header: None,
            kind: ChannelType::Public,
        };
        let value = serde_json::to_value(&minimal)?;
        assert_eq!(value["team_id"], team_id.to_string());
        assert_eq!(value["name"], "infra");
        assert_eq!(value["display_name"], "Infra");
        assert_eq!(value["type"], "O");
        assert!(value.get("purpose").is_none());
        assert!(value.get("header").is_none());

        let full = CreateChannelRequest {
            purpose: Some("Ops".to_owned()),
            header: Some("Runbooks".to_owned()),
            kind: ChannelType::Private,
            ..minimal
        };
        let full_val = serde_json::to_value(&full)?;
        assert_eq!(full_val["type"], "P");
        assert_eq!(full_val["purpose"], "Ops");
        assert_eq!(full_val["header"], "Runbooks");
        Ok(())
    }

    #[test]
    fn patch_channel_request_is_empty_and_omits_unset_fields() -> Result<(), serde_json::Error> {
        let empty = PatchChannelRequest::default();
        assert!(empty.is_empty());
        assert_eq!(serde_json::to_string(&empty)?, "{}");

        let partial = PatchChannelRequest {
            display_name: Some("Platform".to_owned()),
            header: Some("New topic".to_owned()),
            ..PatchChannelRequest::default()
        };
        assert!(!partial.is_empty());
        let val = serde_json::to_value(&partial)?;
        assert_eq!(val["display_name"], "Platform");
        assert_eq!(val["header"], "New topic");
        assert!(val.get("name").is_none());
        assert!(val.get("purpose").is_none());
        Ok(())
    }

    #[test]
    fn search_channels_request_omits_empty_and_none_fields() -> Result<(), serde_json::Error> {
        let minimal = SearchChannelsRequest {
            term: "ops".to_owned(),
            ..SearchChannelsRequest::default()
        };
        assert_eq!(serde_json::to_string(&minimal)?, r#"{"term":"ops"}"#);

        let team_id = Uuid::from_u128(99);
        let full = SearchChannelsRequest {
            term: "ops".to_owned(),
            team_ids: vec![team_id],
            public: Some(true),
            private: Some(false),
            deleted: Some(false),
            page: Some(2),
            per_page: Some(50),
        };
        let val = serde_json::to_value(&full)?;
        assert_eq!(val["team_ids"], serde_json::json!([team_id]));
        assert_eq!(val["public"], true);
        assert_eq!(val["private"], false);
        assert_eq!(val["deleted"], false);
        assert_eq!(val["page"], 2);
        assert_eq!(val["per_page"], 50);
        Ok(())
    }

    #[test]
    fn update_channel_privacy_request_uses_privacy_wire_key() -> Result<(), serde_json::Error> {
        let to_private = UpdateChannelPrivacyRequest {
            privacy: ChannelType::Private,
        };
        assert_eq!(serde_json::to_string(&to_private)?, r#"{"privacy":"P"}"#);

        let to_public = UpdateChannelPrivacyRequest {
            privacy: ChannelType::Public,
        };
        assert_eq!(serde_json::to_string(&to_public)?, r#"{"privacy":"O"}"#);
        Ok(())
    }

    #[test]
    fn search_channels_response_decodes_bare_array_and_wrapped_object()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(42);
        let ch_json = format!(
            r#"{{"id":"{ch_id}","type":"O","display_name":"Ops","name":"ops","delete_at":1700000000000}}"#
        );

        let bare: SearchChannelsResponse = serde_json::from_str(&format!("[{ch_json}]"))?;
        let bare_channels: Vec<Channel> = bare.into_channels();
        assert_eq!(bare_channels.len(), 1);
        assert_eq!(bare_channels[0].id, ch_id);
        assert!(bare_channels[0].is_archived());

        let wrapped: SearchChannelsResponse =
            serde_json::from_str(&format!(r#"{{"channels":[{ch_json}]}}"#))?;
        let wrapped_channels = wrapped.into_channels();
        assert_eq!(wrapped_channels.len(), 1);
        assert_eq!(wrapped_channels[0].id, ch_id);

        let null_wrapped: SearchChannelsResponse = serde_json::from_str(r#"{"channels":null}"#)?;
        assert_eq!(null_wrapped.into_channels(), []);
        Ok(())
    }

    #[test]
    fn convert_group_message_request_serializes_all_required_fields()
    -> Result<(), serde_json::Error> {
        let channel_id = Uuid::from_u128(10);
        let team_id = Uuid::from_u128(20);
        let req = ConvertGroupMessageRequest {
            channel_id,
            team_id,
            display_name: "Project Alpha".to_owned(),
            name: "project-alpha".to_owned(),
        };
        let value = serde_json::to_value(&req)?;
        assert_eq!(value["channel_id"], channel_id.to_string());
        assert_eq!(value["team_id"], team_id.to_string());
        assert_eq!(value["display_name"], "Project Alpha");
        assert_eq!(value["name"], "project-alpha");
        Ok(())
    }
}
