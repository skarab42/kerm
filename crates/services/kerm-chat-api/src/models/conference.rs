//! kChat conference (`/api/v4/conferences`) response models.

use kerm_core::BearerToken;
use serde::{
    Deserialize,
    de::{self, Deserializer},
};
use serde_json::Value;

use crate::quirks::null_or_default;

/// An active kMeet conference attached to a kChat channel (`GET /api/v4/conferences`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Conference {
    /// Conference / call identifier.
    pub id: String,
    /// Associated kChat channel identifier.
    pub channel_id: String,
    /// Base kMeet room URL (without JWT query parameters).
    pub url: String,
    /// User identifier of the conference initiator.
    #[serde(default, deserialize_with = "null_or_default")]
    pub user_id: String,
    /// Creation timestamp (milliseconds since Unix epoch).
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: i64,
    /// Current participant identifiers (tolerant of JSON arrays, objects, or `null`).
    #[serde(default, deserialize_with = "tolerant_participants")]
    pub participants: Vec<String>,
}

/// Authenticated join credentials returned by `POST /api/v4/conferences` and
/// `POST /api/v4/conferences/:call_id/answer`.
///
/// `jwt` is stored as a [`BearerToken`], so [`std::fmt::Debug`] always redacts it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConferenceJoin {
    /// Conference / call identifier.
    pub id: String,
    /// Associated kChat channel identifier.
    pub channel_id: String,
    /// Base kMeet room URL.
    pub url: String,
    /// Short-lived JWT authenticating the user in the kMeet room.
    #[serde(deserialize_with = "deserialize_bearer_token")]
    pub jwt: BearerToken,
    /// Optional human-readable room or channel name.
    #[serde(default, deserialize_with = "null_or_default")]
    pub name: String,
}

fn deserialize_bearer_token<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BearerToken, D::Error> {
    BearerToken::parse(&String::deserialize(deserializer)?).map_err(de::Error::custom)
}

fn tolerant_participants<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        Some(Value::Array(items)) => Ok(items.iter().filter_map(extract_participant_id).collect()),
        Some(Value::Object(map)) => Ok(map
            .into_iter()
            .map(|(k, v)| {
                if k.chars().all(|c| c.is_ascii_digit()) {
                    extract_participant_id(&v).unwrap_or(k)
                } else {
                    k
                }
            })
            .collect()),
        _ => Ok(Vec::new()),
    }
}

fn extract_participant_id(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return (!text.is_empty()).then(|| text.to_owned());
    }
    value
        .get("id")
        .or_else(|| value.get("user_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{Conference, ConferenceJoin};

    #[test]
    fn deserializes_conference_with_array_map_and_null_participants() {
        let with_array: Result<Conference, _> = serde_json::from_str(
            r#"{
                "id": "call-1",
                "channel_id": "chan-1",
                "url": "https://kmeet.infomaniak.com/room-abc",
                "user_id": "user-1",
                "create_at": 1700000000000,
                "participants": ["user-1", "user-2"]
            }"#,
        );
        assert!(with_array.is_ok());
        if let Ok(conf) = with_array {
            assert_eq!(conf.id, "call-1");
            assert_eq!(conf.participants, vec!["user-1", "user-2"]);
        }

        let with_map: Result<Conference, _> = serde_json::from_str(
            r#"{
                "id": "call-2",
                "channel_id": "chan-2",
                "url": "https://kmeet.infomaniak.com/room-def",
                "participants": {"user-a": {"present": true}, "user-b": {"present": false}}
            }"#,
        );
        assert!(with_map.is_ok());
        if let Ok(conf) = with_map {
            assert_eq!(conf.create_at, 0);
            assert_eq!(conf.participants.len(), 2);
            assert!(conf.participants.contains(&"user-a".to_owned()));
            assert!(conf.participants.contains(&"user-b".to_owned()));
        }

        let with_null: Result<Conference, _> = serde_json::from_str(
            r#"{
                "id": "call-3",
                "channel_id": "chan-3",
                "url": "https://kmeet.infomaniak.com/room-ghi",
                "create_at": null,
                "participants": null
            }"#,
        );
        assert!(with_null.is_ok());
        if let Ok(conf) = with_null {
            assert_eq!(conf.create_at, 0);
            assert_eq!(conf.participants, Vec::<String>::new());
        }
    }

    #[test]
    fn conference_join_redacts_jwt_in_debug() {
        let secret = "eyJhbGciOiJIUzI1NiJ9.supersecretpayload.signature123";
        let payload = format!(
            r#"{{
                "id": "call-9",
                "channel_id": "chan-9",
                "url": "https://kmeet.infomaniak.com/room-xyz",
                "jwt": "{secret}",
                "name": "Engineering"
            }}"#
        );
        let parsed: Result<ConferenceJoin, _> = serde_json::from_str(&payload);
        assert!(parsed.is_ok());
        if let Ok(join) = parsed {
            assert_eq!(join.jwt.expose_secret(), secret);
            assert_eq!(join.name, "Engineering");
            let debug_output = format!("{join:?}");
            assert!(!debug_output.contains(secret));
            assert!(debug_output.contains("BearerToken([REDACTED])"));
        }
    }

    #[test]
    fn conference_join_rejects_empty_jwt() {
        let payload = r#"{
            "id": "call-9",
            "channel_id": "chan-9",
            "url": "https://kmeet.infomaniak.com/room-xyz",
            "jwt": "   "
        }"#;
        assert!(serde_json::from_str::<ConferenceJoin>(payload).is_err());
    }
}
