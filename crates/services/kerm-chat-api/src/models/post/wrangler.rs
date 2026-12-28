//! Wrangler (`system_wrangler`) move-thread system post models and helpers.

use std::collections::BTreeMap;

use serde_json::Value;

/// Mattermost/kChat post `type` value for Wrangler move-thread system notices.
pub const WRANGLER_POST_TYPE: &str = "system_wrangler";

/// Known `TranslationID` values emitted by Mattermost/kChat Wrangler on `system_wrangler` posts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WranglerTranslation {
    /// Multiple messages were moved to another public or private channel
    /// (`"app.post.move_thread_command.channel.multiple_messages"`).
    ChannelMultipleMessages,
    /// A single message was moved to another public or private channel
    /// (`"app.post.move_thread_command.channel.one_message"`).
    ChannelOneMessage,
    /// Multiple messages were moved to a direct or group channel
    /// (`"app.post.move_thread_command.direct_or_group.multiple_messages"`).
    DirectOrGroupMultipleMessages,
    /// A single message was moved to a direct or group channel
    /// (`"app.post.move_thread_command.direct_or_group.one_message"`).
    DirectOrGroupOneMessage,
    /// Destination notice indicating a thread was moved from another channel
    /// (`"app.post.move_thread.from_another_channel"`).
    FromAnotherChannel,
    /// Missing, blank, or unrecognized `TranslationID` (UI falls back to `post.message`).
    Unknown,
}

impl WranglerTranslation {
    /// Parses a wire `props["TranslationID"]` value into a [`WranglerTranslation`].
    #[must_use]
    pub fn from_wire_id(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("app.post.move_thread_command.channel.multiple_messages") => {
                Self::ChannelMultipleMessages
            }
            Some("app.post.move_thread_command.channel.one_message") => Self::ChannelOneMessage,
            Some("app.post.move_thread_command.direct_or_group.multiple_messages") => {
                Self::DirectOrGroupMultipleMessages
            }
            Some("app.post.move_thread_command.direct_or_group.one_message") => {
                Self::DirectOrGroupOneMessage
            }
            Some("app.post.move_thread.from_another_channel") => Self::FromAnotherChannel,
            _ => Self::Unknown,
        }
    }
}

/// Structured metadata extracted from a `system_wrangler` post's `props` map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WranglerPostInfo {
    /// Parsed `TranslationID` variant (`Unknown` when absent or unrecognized).
    pub translation: WranglerTranslation,
    /// Optional non-empty trimmed permalink to the moved thread (`MovedThreadPermalink`).
    pub moved_thread_permalink: Option<String>,
    /// Optional count of moved messages (`NumMessages`), tolerating JSON integers or numeric strings.
    pub num_messages: Option<u64>,
}

/// Parses [`WranglerPostInfo`] from a `system_wrangler` post's `props` map.
pub(crate) fn parse_wrangler_info(props: &BTreeMap<String, Value>) -> WranglerPostInfo {
    let translation =
        WranglerTranslation::from_wire_id(props.get("TranslationID").and_then(Value::as_str));
    let moved_thread_permalink = props
        .get("MovedThreadPermalink")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let num_messages = props.get("NumMessages").and_then(parse_optional_u64);
    WranglerPostInfo {
        translation,
        moved_thread_permalink,
        num_messages,
    }
}

fn parse_optional_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(num) => num.as_u64(),
        Value::String(raw) => raw.trim().parse::<u64>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{WRANGLER_POST_TYPE, WranglerPostInfo, WranglerTranslation};
    use crate::models::post::Post;

    fn post_with_kind_and_props(
        kind: Option<&str>,
        props: &serde_json::Value,
    ) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000040",
            "channel_id": "00000000-0000-0000-0000-000000000041",
            "user_id": "00000000-0000-0000-0000-000000000042",
            "type": kind,
            "message": "Thread moved fallback",
            "create_at": 1_765_026_000_000_u64,
            "props": props,
        }))
    }

    #[test]
    fn wrangler_post_identifies_as_both_wrangler_and_system() -> Result<(), serde_json::Error> {
        let wrangler = post_with_kind_and_props(Some(WRANGLER_POST_TYPE), &json!({}))?;
        assert_eq!(WRANGLER_POST_TYPE, "system_wrangler");
        assert!(wrangler.is_wrangler());
        assert!(wrangler.is_system());
        assert!(wrangler.wrangler_info().is_some());

        let regular = post_with_kind_and_props(
            None,
            &json!({
                "TranslationID": "app.post.move_thread.from_another_channel"
            }),
        )?;
        assert!(!regular.is_wrangler());
        assert!(!regular.is_system());
        assert_eq!(regular.wrangler_info(), None);

        let other_system = post_with_kind_and_props(Some("system_join_channel"), &json!({}))?;
        assert!(!other_system.is_wrangler());
        assert!(other_system.is_system());
        assert_eq!(other_system.wrangler_info(), None);
        Ok(())
    }

    #[test]
    fn wrangler_info_parses_all_five_translation_ids() -> Result<(), serde_json::Error> {
        for (wire_id, expected) in [
            (
                "app.post.move_thread_command.channel.multiple_messages",
                WranglerTranslation::ChannelMultipleMessages,
            ),
            (
                "app.post.move_thread_command.channel.one_message",
                WranglerTranslation::ChannelOneMessage,
            ),
            (
                "app.post.move_thread_command.direct_or_group.multiple_messages",
                WranglerTranslation::DirectOrGroupMultipleMessages,
            ),
            (
                "app.post.move_thread_command.direct_or_group.one_message",
                WranglerTranslation::DirectOrGroupOneMessage,
            ),
            (
                "app.post.move_thread.from_another_channel",
                WranglerTranslation::FromAnotherChannel,
            ),
        ] {
            let post = post_with_kind_and_props(
                Some(WRANGLER_POST_TYPE),
                &json!({
                    "TranslationID": wire_id,
                    "MovedThreadPermalink": "  https://acme.kchat.infomaniak.com/acme/pl/abc  ",
                    "NumMessages": 4,
                }),
            )?;
            assert_eq!(
                post.wrangler_info(),
                Some(WranglerPostInfo {
                    translation: expected,
                    moved_thread_permalink: Some(
                        "https://acme.kchat.infomaniak.com/acme/pl/abc".to_owned()
                    ),
                    num_messages: Some(4),
                }),
                "wire_id={wire_id}"
            );
        }
        Ok(())
    }

    #[test]
    fn wrangler_info_handles_php_numeric_strings_and_missing_or_invalid_fields()
    -> Result<(), serde_json::Error> {
        let php_string = post_with_kind_and_props(
            Some(WRANGLER_POST_TYPE),
            &json!({
                "TranslationID": "app.post.move_thread_command.channel.multiple_messages",
                "NumMessages": " 7 ",
                "MovedThreadPermalink": "   ",
            }),
        )?;
        assert_eq!(
            php_string.wrangler_info(),
            Some(WranglerPostInfo {
                translation: WranglerTranslation::ChannelMultipleMessages,
                moved_thread_permalink: None,
                num_messages: Some(7),
            })
        );

        let unknown_empty = WranglerPostInfo {
            translation: WranglerTranslation::Unknown,
            moved_thread_permalink: None,
            num_messages: None,
        };
        for bad_count in [
            json!(-3),
            json!("-3"),
            json!("abc"),
            json!(1.5),
            json!(true),
        ] {
            let post = post_with_kind_and_props(
                Some(WRANGLER_POST_TYPE),
                &json!({
                    "TranslationID": "app.post.unknown_variant",
                    "NumMessages": bad_count,
                    "MovedThreadPermalink": "",
                }),
            )?;
            assert_eq!(
                post.wrangler_info(),
                Some(unknown_empty.clone()),
                "bad_count={bad_count}"
            );
        }

        let missing = post_with_kind_and_props(Some(WRANGLER_POST_TYPE), &json!({}))?;
        assert_eq!(missing.wrangler_info(), Some(unknown_empty));
        Ok(())
    }
}
