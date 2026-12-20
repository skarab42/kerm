//! Slash command autocomplete and execution models for Infomaniak kChat `/api/v4/*commands*` endpoints.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::quirks::{empty_array_or_map, empty_array_or_object, null_or_default};

/// Autocomplete suggestion returned by `GET /api/v4/teams/{team_id}/commands/autocomplete_suggestions`.
///
/// Live kChat returns `PascalCase` JSON keys (`Complete`, `Suggestion`, `Hint`, `Description`,
/// `IconData`); lowercase aliases are also accepted for compatibility with fixtures.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct CommandSuggestion {
    /// Text inserted to complete the command trigger or argument.
    #[serde(
        default,
        rename = "Complete",
        alias = "complete",
        deserialize_with = "null_or_default"
    )]
    pub complete: String,
    /// Display label for the suggested command or argument.
    #[serde(
        default,
        rename = "Suggestion",
        alias = "suggestion",
        deserialize_with = "null_or_default"
    )]
    pub suggestion: String,
    /// Optional parameter hint (e.g. `"[message]"`).
    #[serde(
        default,
        rename = "Hint",
        alias = "hint",
        deserialize_with = "null_or_default"
    )]
    pub hint: String,
    /// Short human-readable description of the command.
    #[serde(
        default,
        rename = "Description",
        alias = "description",
        deserialize_with = "null_or_default"
    )]
    pub description: String,
    /// Optional icon URL or data string (`IconData`).
    #[serde(
        default,
        rename = "IconData",
        alias = "icon_data",
        deserialize_with = "null_or_default"
    )]
    pub icon_data: String,
}

/// Request payload for `POST /api/v4/commands/execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExecuteCommandRequest {
    /// Target channel UUID where the command is invoked.
    pub channel_id: Uuid,
    /// Workspace team UUID.
    pub team_id: Uuid,
    /// Full slash command string starting with `'/'` (e.g. `"/online"`).
    pub command: String,
    /// Optional root post UUID when executing a command inside a thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_id: Option<Uuid>,
}

/// Delivery visibility returned in [`CommandResponse::response_type`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandResponseType {
    /// Posted publicly into the channel (`"in_channel"`).
    InChannel,
    /// Visible only to the invoking user (`"ephemeral"`).
    Ephemeral,
    /// Forward-compatible fallback for unrecognized non-empty response types.
    Unknown(String),
}

impl CommandResponseType {
    fn from_wire(raw: &str) -> Self {
        match raw {
            "in_channel" => Self::InChannel,
            "ephemeral" => Self::Ephemeral,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

impl<'de> Deserialize<'de> for CommandResponseType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_wire(&raw))
    }
}

fn deserialize_optional_response_type<'de, D>(
    deserializer: D,
) -> Result<Option<CommandResponseType>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(CommandResponseType::from_wire))
}

/// Response payload returned by `POST /api/v4/commands/execute`.
///
/// Live kChat's PHP/Laravel backend returns `[]` (an empty JSON array) on silent success
/// (for example `/online`). `null`, `[]`, and `{}` all deserialize to [`CommandResponse::default`],
/// while non-empty arrays are rejected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandResponse {
    /// Optional visibility type (`None` when absent, `null`, or `""`).
    pub response_type: Option<CommandResponseType>,
    /// Optional Markdown response text.
    pub text: String,
    /// Optional author username override returned by the command.
    pub username: String,
    /// Optional Mattermost/Slack-style structured message attachments.
    pub attachments: Vec<Value>,
    /// Optional arbitrary command response properties (handles PHP `[]`).
    pub props: BTreeMap<String, Value>,
    /// Optional redirect URL returned by the command.
    pub goto_location: String,
    /// Optional interactive dialog trigger ID (e.g. `/poll`).
    pub trigger_id: String,
}

#[derive(Default, Deserialize)]
struct CommandResponseRaw {
    #[serde(default, deserialize_with = "deserialize_optional_response_type")]
    response_type: Option<CommandResponseType>,
    #[serde(default, deserialize_with = "null_or_default")]
    text: String,
    #[serde(default, deserialize_with = "null_or_default")]
    username: String,
    #[serde(default, deserialize_with = "null_or_default")]
    attachments: Vec<Value>,
    #[serde(default, deserialize_with = "empty_array_or_map")]
    props: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "null_or_default")]
    goto_location: String,
    #[serde(default, deserialize_with = "null_or_default")]
    trigger_id: String,
}

impl<'de> Deserialize<'de> for CommandResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw: CommandResponseRaw = empty_array_or_object(deserializer)?;
        Ok(Self {
            response_type: raw.response_type,
            text: raw.text,
            username: raw.username,
            attachments: raw.attachments,
            props: raw.props,
            goto_location: raw.goto_location,
            trigger_id: raw.trigger_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandResponse, CommandResponseType, CommandSuggestion};

    #[test]
    fn command_suggestion_decodes_pascal_case_lowercase_and_nulls() -> Result<(), serde_json::Error>
    {
        let pascal: CommandSuggestion = serde_json::from_str(
            r#"{
                "Complete": "online",
                "Suggestion": "/online",
                "Hint": "",
                "Description": "Set status to online",
                "IconData": null
            }"#,
        )?;
        assert_eq!(pascal.complete, "online");
        assert_eq!(pascal.suggestion, "/online");
        assert_eq!(pascal.hint, "");
        assert_eq!(pascal.description, "Set status to online");
        assert_eq!(pascal.icon_data, "");

        let lower: CommandSuggestion =
            serde_json::from_str(r#"{"complete": "poll", "suggestion": "/poll"}"#)?;
        assert_eq!(lower.complete, "poll");
        assert_eq!(lower.suggestion, "/poll");
        assert_eq!(lower.hint, "");
        Ok(())
    }

    #[test]
    fn command_response_handles_empty_array_null_object_and_rejects_non_empty_array()
    -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::from_str::<CommandResponse>("[]")?,
            CommandResponse::default()
        );
        assert_eq!(
            serde_json::from_str::<CommandResponse>("null")?,
            CommandResponse::default()
        );
        assert_eq!(
            serde_json::from_str::<CommandResponse>("{}")?,
            CommandResponse::default()
        );
        assert!(serde_json::from_str::<CommandResponse>("[1]").is_err());

        let unknown: CommandResponse = serde_json::from_str(
            r#"{"response_type": "custom_mode", "text": "ok", "goto_location": null}"#,
        )?;
        assert_eq!(
            unknown.response_type,
            Some(CommandResponseType::Unknown("custom_mode".to_owned()))
        );
        assert_eq!(unknown.text, "ok");
        assert_eq!(unknown.goto_location, "");
        Ok(())
    }

    #[test]
    fn command_response_decodes_username_attachments_and_props_with_php_quirks()
    -> Result<(), serde_json::Error> {
        let rich: CommandResponse = serde_json::from_str(
            r#"{
                "response_type": "ephemeral",
                "text": "Status summary",
                "username": "Deploy Bot",
                "attachments": [{"title": "Build #42", "color": "good"}],
                "props": {"custom_key": "custom_val"}
            }"#,
        )?;
        assert_eq!(rich.response_type, Some(CommandResponseType::Ephemeral));
        assert_eq!(rich.text, "Status summary");
        assert_eq!(rich.username, "Deploy Bot");
        assert_eq!(rich.attachments.len(), 1);
        assert_eq!(
            rich.props.get("custom_key"),
            Some(&serde_json::json!("custom_val"))
        );

        let php_quirks: CommandResponse = serde_json::from_str(
            r#"{
                "response_type": "ephemeral",
                "text": "ok",
                "username": null,
                "attachments": null,
                "props": []
            }"#,
        )?;
        assert_eq!(php_quirks.username, "");
        assert_eq!(php_quirks.attachments, Vec::<serde_json::Value>::new());
        assert!(php_quirks.props.is_empty());

        let null_props: CommandResponse = serde_json::from_str(r#"{"props": null}"#)?;
        assert!(null_props.props.is_empty());
        Ok(())
    }
}
