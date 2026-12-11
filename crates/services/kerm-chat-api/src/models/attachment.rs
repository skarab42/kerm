//! Mattermost/Slack-style webhook message attachments stored in `Post.props["attachments"]`.

use serde::{Deserialize, de::Deserializer};
use serde_json::Value;

use crate::quirks::{null_or_default, php_bool};

/// Key/value field inside a [`MessageAttachment`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AttachmentField {
    /// Optional field heading.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional field value (accepts string, number, boolean, or `null` on the wire).
    #[serde(default, deserialize_with = "optional_scalar_string")]
    pub value: Option<String>,
    /// Hint indicating the field is short enough to display side-by-side with another short field.
    #[serde(default, deserialize_with = "php_bool")]
    pub short: bool,
}

impl AttachmentField {
    /// Returns `true` when either `title` or `value` contains non-whitespace text.
    #[must_use]
    pub fn has_content(&self) -> bool {
        non_empty(self.title.as_deref()).is_some() || non_empty(self.value.as_deref()).is_some()
    }
}

/// Structured webhook/integration attachment from `Post.props["attachments"]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct MessageAttachment {
    /// Plain-text summary displayed when no rich fields are present.
    #[serde(default)]
    pub fallback: Option<String>,
    /// Optional accent color (`#RRGGBB`, `#RGB`, or named `good` / `warning` / `danger`).
    #[serde(default)]
    pub color: Option<String>,
    /// Optional text displayed above the attachment card.
    #[serde(default)]
    pub pretext: Option<String>,
    /// Optional author display name inside the attachment card.
    #[serde(default)]
    pub author_name: Option<String>,
    /// Optional URL associated with `author_name`.
    #[serde(default)]
    pub author_link: Option<String>,
    /// Optional bold heading inside the attachment card.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional URL associated with `title`.
    #[serde(default)]
    pub title_link: Option<String>,
    /// Optional Markdown body text inside the attachment card.
    #[serde(default)]
    pub text: Option<String>,
    /// Optional tabular key/value fields.
    #[serde(default, deserialize_with = "null_or_default")]
    pub fields: Vec<AttachmentField>,
    /// Optional muted footer text at the bottom of the card.
    #[serde(default)]
    pub footer: Option<String>,
    /// Optional full-size image URL.
    #[serde(default)]
    pub image_url: Option<String>,
    /// Optional thumbnail image URL.
    #[serde(default)]
    pub thumb_url: Option<String>,
}

impl MessageAttachment {
    /// Returns `true` if any structured display field (other than `fallback`) is non-empty.
    #[must_use]
    pub fn has_rich_content(&self) -> bool {
        non_empty(self.pretext.as_deref()).is_some()
            || non_empty(self.author_name.as_deref()).is_some()
            || non_empty(self.title.as_deref()).is_some()
            || non_empty(self.text.as_deref()).is_some()
            || non_empty(self.footer.as_deref()).is_some()
            || self.fields.iter().any(AttachmentField::has_content)
    }

    /// Returns the first non-empty text summary (`title`, `pretext`, `text`, or `fallback`).
    #[must_use]
    pub fn summary(&self) -> Option<&str> {
        [
            self.title.as_deref(),
            self.pretext.as_deref(),
            self.text.as_deref(),
            self.fallback.as_deref(),
        ]
        .into_iter()
        .find_map(non_empty)
    }
}

/// Returns the first non-empty attachment summary from a `props` map, if any.
#[must_use]
pub(crate) fn attachment_summary_from_props(
    props: &std::collections::BTreeMap<String, Value>,
) -> Option<String> {
    props
        .get("attachments")
        .map_or_default(parse_message_attachments)
        .into_iter()
        .find_map(|attachment| attachment.summary().map(str::to_owned))
}

/// Parses `Post.props["attachments"]` defensively, logging and skipping malformed entries.
#[must_use]
pub(crate) fn parse_message_attachments(raw: &Value) -> Vec<MessageAttachment> {
    match raw {
        Value::Null => Vec::new(),
        Value::Array(items) => {
            let mut parsed = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                match serde_json::from_value::<MessageAttachment>(item.clone()) {
                    Ok(attachment) => parsed.push(attachment),
                    Err(error) => {
                        tracing::debug!(index, %error, "ignoring malformed props.attachments entry");
                    }
                }
            }
            parsed
        }
        other => {
            tracing::debug!(kind = ?other, "ignoring non-array props.attachments value");
            Vec::new()
        }
    }
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn optional_scalar_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(Value::Bool(flag)) => Ok(Some(flag.to_string())),
        Some(Value::Number(num)) => Ok(Some(num.to_string())),
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected string, number, boolean, or null, got {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::MessageAttachment;
    use crate::models::post::Post;

    fn post_with_props(props: &serde_json::Value) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": Uuid::from_u128(3),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": props,
        }))
    }

    #[test]
    fn parses_rich_webhook_attachment_with_scalar_field_values_and_php_bool()
    -> Result<(), serde_json::Error> {
        let post = post_with_props(&json!({
            "attachments": [{
                "fallback": "Fallback text",
                "color": "#D63232",
                "pretext": "Alerting notification",
                "author_name": "Alertmanager",
                "author_link": "https://alerts.example.com",
                "title": "[FIRING:1] HighCPU",
                "title_link": "https://grafana.example.com/alerts",
                "text": "CPU > 95%",
                "fields": [
                    { "title": "Count", "value": 42, "short": 1 },
                    { "title": "Active", "value": true, "short": false },
                    { "title": "Nullable", "value": null, "short": null }
                ],
                "footer": "Grafana",
                "image_url": "https://example.com/img.png",
                "thumb_url": "https://example.com/thumb.png"
            }]
        }))?;

        let attachments = post.message_attachments();
        assert_eq!(attachments.len(), 1);
        let att = &attachments[0];
        assert_eq!(att.color.as_deref(), Some("#D63232"));
        assert_eq!(att.pretext.as_deref(), Some("Alerting notification"));
        assert_eq!(att.author_name.as_deref(), Some("Alertmanager"));
        assert_eq!(
            att.title_link.as_deref(),
            Some("https://grafana.example.com/alerts")
        );
        assert_eq!(att.footer.as_deref(), Some("Grafana"));
        assert_eq!(att.fields.len(), 3);
        assert_eq!(att.fields[0].value.as_deref(), Some("42"));
        assert!(att.fields[0].short);
        assert_eq!(att.fields[1].value.as_deref(), Some("true"));
        assert!(!att.fields[1].short);
        assert_eq!(att.fields[2].value, None);
        assert!(att.has_rich_content());
        assert_eq!(
            post.attachment_summary().as_deref(),
            Some("[FIRING:1] HighCPU")
        );
        Ok(())
    }

    #[test]
    fn skips_malformed_entries_and_handles_non_array_props_attachments()
    -> Result<(), serde_json::Error> {
        let non_array = post_with_props(&json!({ "attachments": "not-an-array" }))?;
        assert_eq!(
            non_array.message_attachments(),
            Vec::<MessageAttachment>::new()
        );
        assert_eq!(non_array.attachment_summary(), None);

        let mixed = post_with_props(&json!({
            "attachments": [
                "not-an-object",
                { "fallback": "Recovered entry", "fields": null },
                { "title": 12345 }
            ]
        }))?;
        let parsed = mixed.message_attachments();
        assert_eq!(parsed.len(), 1);
        assert!(!parsed[0].has_rich_content());
        assert_eq!(parsed[0].fallback.as_deref(), Some("Recovered entry"));
        assert_eq!(
            mixed.attachment_summary().as_deref(),
            Some("Recovered entry")
        );
        Ok(())
    }

    #[test]
    fn attachment_summary_follows_title_pretext_text_fallback_precedence()
    -> Result<(), serde_json::Error> {
        let pretext_only = post_with_props(&json!({
            "attachments": [{ "pretext": "Pretext first", "text": "Body second", "fallback": "Fallback third" }]
        }))?;
        assert_eq!(
            pretext_only.attachment_summary().as_deref(),
            Some("Pretext first")
        );

        let text_only = post_with_props(&json!({
            "attachments": [{ "title": "   ", "text": "Body text", "fallback": "Fallback" }]
        }))?;
        assert_eq!(text_only.attachment_summary().as_deref(), Some("Body text"));
        Ok(())
    }
}
