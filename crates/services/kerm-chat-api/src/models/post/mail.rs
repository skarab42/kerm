//! Email attachment (`mail_attachment`) post models and defensive `props` parser.

use std::collections::BTreeMap;

use serde_json::Value;

/// Infomaniak kChat post `type` value for forwarded email attachment posts.
pub const MAIL_ATTACHMENT_POST_TYPE: &str = "mail_attachment";

/// Structured metadata extracted from a `mail_attachment` post's `props["mail_attachment"]` object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailAttachmentInfo {
    /// Optional non-empty sender display name or email address (`from`).
    pub from: Option<String>,
    /// Optional non-empty recipient display name or email address (`to`).
    pub to: Option<String>,
    /// Optional non-empty email subject line (`subject`).
    pub subject: Option<String>,
    /// Optional email creation timestamp in Unix seconds (`created_at`).
    pub created_at_secs: Option<u64>,
}

impl MailAttachmentInfo {
    /// Returns the email creation timestamp in Unix milliseconds (`created_at_secs * 1_000`).
    #[must_use]
    pub const fn created_at_ms(&self) -> Option<u64> {
        match self.created_at_secs {
            Some(secs) => Some(secs.saturating_mul(1_000)),
            None => None,
        }
    }

    /// Returns `true` when at least one structured field carries non-empty content.
    #[must_use]
    pub fn has_content(&self) -> bool {
        non_empty(self.from.as_deref()).is_some()
            || non_empty(self.to.as_deref()).is_some()
            || non_empty(self.subject.as_deref()).is_some()
            || self.created_at_secs.is_some()
    }

    /// Returns a clean plain-text summary for clipboard and preview fallbacks
    /// (`"<subject> — <from>"`, `"<subject>"`, `"<from>"`, or `"<to>"`).
    #[must_use]
    pub fn summary(&self) -> Option<String> {
        let subject = non_empty(self.subject.as_deref());
        let from = non_empty(self.from.as_deref());
        match (subject, from) {
            (Some(subject), Some(from)) => Some(format!("{subject} — {from}")),
            (Some(subject), None) => Some(subject.to_owned()),
            (None, Some(from)) => Some(from.to_owned()),
            (None, None) => non_empty(self.to.as_deref()).map(str::to_owned),
        }
    }
}

/// Resolves a plain-text fallback summary from `props["mail_attachment"]` (when
/// `kind == Some("mail_attachment")`) or `props["attachments"]`.
pub(crate) fn fallback_summary_from_kind_and_props(
    kind: Option<&str>,
    props: &BTreeMap<String, Value>,
) -> Option<String> {
    if kind == Some(MAIL_ATTACHMENT_POST_TYPE)
        && let Some(summary) = parse_mail_attachment(props).and_then(|mail| mail.summary())
    {
        return Some(summary);
    }
    crate::models::attachment::attachment_summary_from_props(props)
}

/// Parses [`MailAttachmentInfo`] defensively from `props["mail_attachment"]`.
///
/// Tolerates PHP/Laravel quirks (`null`, absent key, empty array `[]`, numeric-string or float
/// `created_at`, zero/negative timestamps, blank strings) and logs malformed non-empty shapes at
/// `tracing::debug!` without failing post deserialization.
pub(crate) fn parse_mail_attachment(props: &BTreeMap<String, Value>) -> Option<MailAttachmentInfo> {
    let raw = props.get("mail_attachment")?;
    let map = match raw {
        Value::Null => return None,
        Value::Array(items) if items.is_empty() => return None,
        Value::Object(map) => map,
        other => {
            tracing::debug!(
                kind = json_value_kind(other),
                "ignoring malformed props.mail_attachment"
            );
            return None;
        }
    };

    let info = MailAttachmentInfo {
        from: parse_optional_string(map.get("from"), "from"),
        to: parse_optional_string(map.get("to"), "to"),
        subject: parse_optional_string(map.get("subject"), "subject"),
        created_at_secs: parse_optional_timestamp_secs(map.get("created_at")),
    };
    info.has_content().then_some(info)
}

fn parse_optional_string(value: Option<&Value>, field: &'static str) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(raw) => non_empty(Some(raw)).map(str::to_owned),
        other => {
            tracing::debug!(
                field,
                kind = json_value_kind(other),
                "ignoring non-string props.mail_attachment field"
            );
            None
        }
    }
}

fn parse_optional_timestamp_secs(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Null => None,
        Value::Number(num) => parse_number_timestamp_secs(num),
        Value::String(raw) => parse_string_timestamp_secs(raw),
        other => {
            tracing::debug!(
                kind = json_value_kind(other),
                "ignoring non-numeric props.mail_attachment.created_at"
            );
            None
        }
    }
}

fn parse_number_timestamp_secs(num: &serde_json::Number) -> Option<u64> {
    if let Some(secs) = num.as_u64() {
        return (secs > 0).then_some(secs);
    }
    if num.as_i64().is_some_and(|secs| secs <= 0) {
        return None;
    }
    let float = num.as_f64()?;
    if !float.is_finite() || float <= 0.0 {
        return None;
    }
    parse_positive_float_secs(float)
}

fn parse_string_timestamp_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<u64>() {
        return (secs > 0).then_some(secs);
    }
    if trimmed.parse::<i64>().is_ok_and(|secs| secs <= 0) {
        return None;
    }
    if let Ok(float) = trimmed.parse::<f64>() {
        if !float.is_finite() || float <= 0.0 {
            return None;
        }
        return parse_positive_float_secs(float);
    }
    tracing::debug!("ignoring unparseable props.mail_attachment.created_at string");
    None
}

fn parse_positive_float_secs(float: f64) -> Option<u64> {
    let truncated = float.trunc();
    if truncated < 1.0 {
        return None;
    }
    format!("{truncated:.0}")
        .parse::<u64>()
        .ok()
        .filter(|&secs| secs > 0)
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

const fn json_value_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MAIL_ATTACHMENT_POST_TYPE, MailAttachmentInfo};
    use crate::models::post::Post;

    fn post_with_kind_and_props(
        kind: Option<&str>,
        props: &serde_json::Value,
    ) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000050",
            "channel_id": "00000000-0000-0000-0000-000000000051",
            "user_id": "00000000-0000-0000-0000-000000000052",
            "type": kind,
            "message": "",
            "create_at": 1_765_026_000_000_u64,
            "props": props,
        }))
    }

    #[test]
    fn parses_full_kchat_mail_attachment_payload() -> Result<(), serde_json::Error> {
        let post = post_with_kind_and_props(
            Some(MAIL_ATTACHMENT_POST_TYPE),
            &json!({
                "mail_attachment": {
                    "from": "  Alice <alice@example.com>  ",
                    "to": "engineering@example.com",
                    "subject": "Q4 Release Checklist",
                    "created_at": 1_730_000_000_u64,
                }
            }),
        )?;
        assert_eq!(MAIL_ATTACHMENT_POST_TYPE, "mail_attachment");
        assert!(post.is_mail_attachment());
        assert!(!post.is_system());

        let expected = MailAttachmentInfo {
            from: Some("Alice <alice@example.com>".to_owned()),
            to: Some("engineering@example.com".to_owned()),
            subject: Some("Q4 Release Checklist".to_owned()),
            created_at_secs: Some(1_730_000_000),
        };
        let info = post.mail_attachment();
        assert_eq!(info, Some(expected.clone()));
        assert_eq!(expected.created_at_ms(), Some(1_730_000_000_000));
        assert!(expected.has_content());
        assert_eq!(
            expected.summary().as_deref(),
            Some("Q4 Release Checklist — Alice <alice@example.com>")
        );
        Ok(())
    }

    #[test]
    fn handles_missing_optional_fields() -> Result<(), serde_json::Error> {
        let subject_only = post_with_kind_and_props(
            Some(MAIL_ATTACHMENT_POST_TYPE),
            &json!({
                "mail_attachment": {
                    "subject": "Invoice #42",
                    "from": "   ",
                    "to": null,
                }
            }),
        )?;
        let info = subject_only.mail_attachment();
        assert_eq!(
            info,
            Some(MailAttachmentInfo {
                from: None,
                to: None,
                subject: Some("Invoice #42".to_owned()),
                created_at_secs: None,
            })
        );
        assert_eq!(
            info.as_ref().and_then(MailAttachmentInfo::created_at_ms),
            None
        );
        assert!(!MailAttachmentInfo::default().has_content());
        assert_eq!(MailAttachmentInfo::default().summary(), None);
        Ok(())
    }

    #[test]
    fn summary_follows_subject_from_to_precedence() -> Result<(), serde_json::Error> {
        let cases = [
            (json!({ "subject": "Invoice #42" }), Some("Invoice #42")),
            (
                json!({ "from": "ops@example.com" }),
                Some("ops@example.com"),
            ),
            (
                json!({ "to": "team@example.com" }),
                Some("team@example.com"),
            ),
        ];
        for (payload, expected) in cases {
            let post = post_with_kind_and_props(
                Some(MAIL_ATTACHMENT_POST_TYPE),
                &json!({ "mail_attachment": payload }),
            )?;
            assert_eq!(
                post.mail_attachment()
                    .as_ref()
                    .and_then(MailAttachmentInfo::summary)
                    .as_deref(),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn parses_numeric_string_and_float_timestamps_and_rejects_invalid_ones()
    -> Result<(), serde_json::Error> {
        for (raw_ts, expected) in [
            (json!(" 1730000123 "), Some(1_730_000_123)),
            (json!(1_730_000_456.75), Some(1_730_000_456)),
            (json!(0), None),
            (json!(-500), None),
            (json!(0.5), None),
            (json!(-12.3), None),
            (json!("0"), None),
            (json!("-42"), None),
            (json!("not-a-timestamp"), None),
            (json!(null), None),
            (json!(true), None),
        ] {
            let post = post_with_kind_and_props(
                Some(MAIL_ATTACHMENT_POST_TYPE),
                &json!({
                    "mail_attachment": {
                        "subject": "Still valid",
                        "created_at": raw_ts,
                    }
                }),
            )?;
            let info = post.mail_attachment();
            assert_eq!(
                info.as_ref().and_then(|m| m.created_at_secs),
                expected,
                "raw_ts={raw_ts}"
            );
            assert_eq!(
                info.as_ref().and_then(|m| m.subject.as_deref()),
                Some("Still valid"),
                "raw_ts={raw_ts}"
            );
        }
        Ok(())
    }

    #[test]
    fn tolerates_empty_and_malformed_mail_attachment_props() -> Result<(), serde_json::Error> {
        for empty_or_malformed in [
            json!({}),
            json!({ "mail_attachment": null }),
            json!({ "mail_attachment": [] }),
            json!({ "mail_attachment": {} }),
            json!({ "mail_attachment": { "from": "  ", "to": "", "subject": null, "created_at": 0 } }),
            json!({ "mail_attachment": ["unexpected"] }),
            json!({ "mail_attachment": "not-an-object" }),
            json!({ "mail_attachment": 123 }),
        ] {
            let post =
                post_with_kind_and_props(Some(MAIL_ATTACHMENT_POST_TYPE), &empty_or_malformed)?;
            assert!(post.is_mail_attachment());
            assert_eq!(post.mail_attachment(), None, "payload={empty_or_malformed}");
        }
        Ok(())
    }

    #[test]
    fn non_mail_post_returns_none_even_with_mail_attachment_props() -> Result<(), serde_json::Error>
    {
        let regular = post_with_kind_and_props(
            None,
            &json!({
                "mail_attachment": {
                    "from": "alice@example.com",
                    "subject": "Ignored on regular post",
                    "created_at": 1_730_000_000_u64,
                }
            }),
        )?;
        assert!(!regular.is_mail_attachment());
        assert_eq!(regular.mail_attachment(), None);
        assert_eq!(regular.fallback_summary(), None);
        Ok(())
    }

    #[test]
    fn fallback_summary_resolves_mail_before_webhook_on_post_and_thread_root()
    -> Result<(), serde_json::Error> {
        use crate::models::thread::ThreadRootPost;

        let both_props = json!({
            "mail_attachment": { "from": "alice@example.com", "subject": "Q4 Plan" },
            "attachments": [{ "title": "Webhook fallback" }],
        });
        let mail_post = post_with_kind_and_props(Some(MAIL_ATTACHMENT_POST_TYPE), &both_props)?;
        assert_eq!(
            mail_post.fallback_summary().as_deref(),
            Some("Q4 Plan — alice@example.com")
        );

        let webhook_post = post_with_kind_and_props(None, &both_props)?;
        assert_eq!(
            webhook_post.fallback_summary().as_deref(),
            Some("Webhook fallback")
        );

        let thread_mail: ThreadRootPost = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000055",
            "channel_id": "00000000-0000-0000-0000-000000000051",
            "user_id": "00000000-0000-0000-0000-000000000052",
            "type": MAIL_ATTACHMENT_POST_TYPE,
            "message": "",
            "props": both_props,
        }))?;
        assert_eq!(
            thread_mail.fallback_summary().as_deref(),
            Some("Q4 Plan — alice@example.com")
        );
        Ok(())
    }
}
