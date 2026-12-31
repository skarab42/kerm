//! Post, attachment metadata, and paginated post-list models.

mod mail;
mod priority;
mod wrangler;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub(crate) use self::{
    mail::fallback_summary_from_kind_and_props, priority::deserialize_optional_post_priority,
};
pub use self::{
    mail::{MAIL_ATTACHMENT_POST_TYPE, MailAttachmentInfo},
    priority::{CreatePostMetadata, PostAcknowledgement, PostPriority, PostPriorityLevel},
    wrangler::{WRANGLER_POST_TYPE, WranglerPostInfo, WranglerTranslation},
};
pub use super::{
    attachment::{AttachmentField, MessageAttachment},
    file::{FileInfo, FileTranscript, FileUploadResponse, TranscriptSegment},
    permalink::PermalinkEmbed,
};
use super::{
    attachment::{attachment_summary_from_props, parse_message_attachments},
    permalink::parse_permalink_embeds,
};
use crate::quirks::{empty_array_or_map, has_limitation, null_or_default, optional_uuid};

/// Mattermost/kChat post `type` value for ephemeral (only-visible-to-you) messages.
pub const EPHEMERAL_POST_TYPE: &str = "system_ephemeral";

/// Mattermost/kChat post `type` value for voice messages.
pub const VOICE_POST_TYPE: &str = "custom_voice";

/// External embed entry inside [`PostMetadata`].
#[derive(Debug, Clone, Deserialize)]
pub struct PostEmbed {
    /// Embed type (`opengraph`, `image`, `link`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Optional target URL.
    #[serde(default)]
    pub url: Option<String>,
    /// Arbitrary embed metadata (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub data: BTreeMap<String, Value>,
}

/// Emoji reaction attached to a [`Post`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    /// Reacting user UUID.
    pub user_id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Emoji shortcode name (without colons).
    pub emoji_name: String,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default)]
    pub create_at: Option<u64>,
}

/// Rich metadata attached to a [`Post`].
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PostMetadata {
    /// External link/image embeds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub embeds: Vec<PostEmbed>,
    /// Attached files.
    #[serde(default, deserialize_with = "null_or_default")]
    pub files: Vec<FileInfo>,
    /// Reactions on this post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reactions: Vec<Reaction>,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(
        default,
        deserialize_with = "priority::deserialize_optional_post_priority"
    )]
    pub priority: Option<PostPriority>,
    /// User acknowledgements recorded on this post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub acknowledgements: Vec<PostAcknowledgement>,
}

/// Single chat message or system event in a kChat channel.
#[derive(Debug, Clone, Deserialize)]
pub struct Post {
    /// Post UUID.
    pub id: Uuid,
    /// Parent channel UUID.
    pub channel_id: Uuid,
    /// Author user UUID.
    pub user_id: Uuid,
    /// Root post UUID when this post is a thread reply (`None` for root messages).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub root_id: Option<Uuid>,
    /// Parent/live post UUID on historical edit-history revision entries (`None` on live posts).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub original_id: Option<Uuid>,
    /// Raw Markdown message body.
    pub message: String,
    /// Post type (`None` or `""` for standard messages, `"system_*"` for system notices).
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    /// Creation timestamp in Unix milliseconds.
    pub create_at: u64,
    /// Last update timestamp in Unix milliseconds.
    #[serde(default)]
    pub update_at: Option<u64>,
    /// Last edit timestamp in Unix milliseconds.
    #[serde(default)]
    pub edit_at: Option<u64>,
    /// Deletion timestamp in Unix milliseconds (`Some(> 0)` when deleted).
    #[serde(default)]
    pub delete_at: Option<u64>,
    /// Whether the post is pinned.
    #[serde(default, deserialize_with = "null_or_default")]
    pub is_pinned: bool,
    /// Number of thread replies on a root post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reply_count: u64,
    /// Timestamp (ms) of the latest reply in this thread.
    #[serde(default)]
    pub last_reply_at: Option<u64>,
    /// Attached file IDs.
    #[serde(default, deserialize_with = "null_or_default")]
    pub file_ids: Vec<String>,
    /// Arbitrary post properties (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
    /// Optional structured metadata (files, embeds, reactions).
    #[serde(default)]
    pub metadata: Option<PostMetadata>,
}

impl Post {
    /// Returns `true` if this post is a `system_*` notice (excluding ephemeral messages) rather
    /// than a user message.
    #[must_use]
    pub fn is_system(&self) -> bool {
        self.kind
            .as_deref()
            .is_some_and(|kind| kind.starts_with("system_") && kind != EPHEMERAL_POST_TYPE)
    }

    /// Returns `true` if this post is an ephemeral (only-visible-to-you) message
    /// (`type == "system_ephemeral"`).
    #[must_use]
    pub fn is_ephemeral(&self) -> bool {
        self.kind.as_deref() == Some(EPHEMERAL_POST_TYPE)
    }

    /// Returns `true` if this post is a Wrangler move-thread system post
    /// (`type == "system_wrangler"`).
    #[must_use]
    pub fn is_wrangler(&self) -> bool {
        self.kind.as_deref() == Some(WRANGLER_POST_TYPE)
    }

    /// Parses structured [`WranglerPostInfo`] from `props` when [`Self::is_wrangler`] is `true`.
    #[must_use]
    pub fn wrangler_info(&self) -> Option<WranglerPostInfo> {
        self.is_wrangler()
            .then(|| wrangler::parse_wrangler_info(&self.props))
    }

    /// Returns `true` if this post is a voice message (`type == "custom_voice"`).
    #[must_use]
    pub fn is_voice(&self) -> bool {
        self.kind.as_deref() == Some(VOICE_POST_TYPE)
    }

    /// Returns `true` if this post is a forwarded email attachment post
    /// (`type == "mail_attachment"`).
    #[must_use]
    pub fn is_mail_attachment(&self) -> bool {
        self.kind.as_deref() == Some(MAIL_ATTACHMENT_POST_TYPE)
    }

    /// Parses structured [`MailAttachmentInfo`] from `props["mail_attachment"]` when
    /// [`Self::is_mail_attachment`] is `true`.
    #[must_use]
    pub fn mail_attachment(&self) -> Option<MailAttachmentInfo> {
        if !self.is_mail_attachment() {
            return None;
        }
        mail::parse_mail_attachment(&self.props)
    }

    /// Returns the primary attached [`FileInfo`] when this post is a voice message.
    #[must_use]
    pub fn voice_file(&self) -> Option<&FileInfo> {
        if !self.is_voice() {
            return None;
        }
        self.metadata.as_ref()?.files.first()
    }

    /// Returns `true` if this post is a reply inside a thread.
    #[must_use]
    pub const fn is_thread_reply(&self) -> bool {
        self.root_id.is_some()
    }

    /// Returns `true` if this post was created by an incoming webhook (`props["from_webhook"]`).
    #[must_use]
    pub fn is_from_webhook(&self) -> bool {
        self.props.get("from_webhook").is_some_and(prop_is_truthy)
    }

    /// Returns `true` if this post was created by a bot integration (`props["from_bot"]`).
    #[must_use]
    pub fn is_from_bot(&self) -> bool {
        self.props.get("from_bot").is_some_and(prop_is_truthy)
    }

    /// Returns `true` if this post was created by a webhook or bot integration.
    #[must_use]
    pub fn is_from_integration(&self) -> bool {
        self.is_from_webhook() || self.is_from_bot()
    }

    /// Returns the custom webhook/bot display name when set (`override_username` taking precedence
    /// over `webhook_display_name`), ignoring empty or whitespace-only values.
    #[must_use]
    pub fn author_override(&self) -> Option<&str> {
        self.non_empty_prop_str("override_username")
            .or_else(|| self.non_empty_prop_str("webhook_display_name"))
    }

    fn non_empty_prop_str(&self, key: &str) -> Option<&str> {
        self.props
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Returns the raw Markdown RHS info card content from `props["card"]`, preserving leading
    /// Markdown indentation while ignoring empty, whitespace-only, or non-string values.
    #[must_use]
    pub fn info_card(&self) -> Option<&str> {
        self.props
            .get("card")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
    }

    /// Parses structured Mattermost/Slack webhook attachments from `props["attachments"]`.
    #[must_use]
    pub fn message_attachments(&self) -> Vec<MessageAttachment> {
        self.props
            .get("attachments")
            .map_or_default(parse_message_attachments)
    }

    /// Returns the first non-empty attachment summary (`title`, `pretext`, `text`, or `fallback`).
    #[must_use]
    pub fn attachment_summary(&self) -> Option<String> {
        attachment_summary_from_props(&self.props)
    }

    /// Returns the canonical plain-text fallback summary for a post when `message` is empty:
    /// structured email attachment summary (`props["mail_attachment"]` on `mail_attachment`
    /// posts), falling back to webhook attachment summary (`props["attachments"]`).
    #[must_use]
    pub fn fallback_summary(&self) -> Option<String> {
        fallback_summary_from_kind_and_props(self.kind.as_deref(), &self.props)
    }

    /// Parses internal kChat permalink preview embeds from `metadata.embeds` (`type == "permalink"`).
    #[must_use]
    pub fn permalink_embeds(&self) -> Vec<PermalinkEmbed> {
        self.metadata
            .as_ref()
            .map_or_default(|meta| parse_permalink_embeds(&meta.embeds))
    }

    /// Returns the structured [`PostPriority`] attached to this post, if any.
    #[must_use]
    pub fn priority(&self) -> Option<&PostPriority> {
        self.metadata.as_ref()?.priority.as_ref()
    }

    /// Returns the post's [`PostPriorityLevel`], defaulting to [`PostPriorityLevel::Standard`].
    #[must_use]
    pub fn priority_level(&self) -> PostPriorityLevel {
        self.priority()
            .map_or(PostPriorityLevel::Standard, |p| p.priority)
    }

    /// Returns `true` when this post requests recipient acknowledgements.
    #[must_use]
    pub fn requests_acknowledgement(&self) -> bool {
        self.priority().is_some_and(|p| p.requested_ack)
    }

    /// Returns `true` when this post has persistent notifications enabled.
    #[must_use]
    pub fn has_persistent_notifications(&self) -> bool {
        self.priority().is_some_and(|p| p.persistent_notifications)
    }

    /// Returns the slice of user acknowledgements recorded on this post.
    #[must_use]
    pub fn acknowledgements(&self) -> &[PostAcknowledgement] {
        self.metadata
            .as_ref()
            .map_or(&[], |meta| meta.acknowledgements.as_slice())
    }
}

/// Paginated post list returned by `GET /api/v4/channels/:channelId/posts`.
#[derive(Debug, Clone, Deserialize)]
pub struct PostList {
    /// Ordered post UUIDs (typically newest-first from the server).
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<Uuid>,
    /// Post map keyed by UUID (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub posts: BTreeMap<Uuid, Post>,
    /// Cursor UUID pointing to older posts beyond the tail of `order` (newest-first).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub next_post_id: Option<Uuid>,
    /// Cursor UUID pointing to newer posts beyond the head of `order` (non-empty when detached from live tail).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub prev_post_id: Option<Uuid>,
    /// Whether more pages exist.
    #[serde(default, deserialize_with = "null_or_default")]
    pub has_next: bool,
    /// Whether history is truncated by the workspace's kSuite plan limit.
    #[serde(default, deserialize_with = "has_limitation")]
    pub has_limitation: bool,
}

/// Request payload for `POST /api/v4/posts`.
#[derive(Debug, Clone, Serialize)]
pub struct CreatePostRequest {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Markdown message body (may be empty when `file_ids` is non-empty).
    pub message: String,
    /// Optional root post UUID when replying in a thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_id: Option<Uuid>,
    /// Optional uploaded file IDs to attach to the post.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_ids: Vec<String>,
    /// Optional structured post metadata (such as priority and acknowledgement flags).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<CreatePostMetadata>,
}

/// Request payload for `PUT /api/v4/posts/:postId/patch`.
#[derive(Debug, Clone, Serialize)]
pub struct PatchPostRequest {
    /// Updated Markdown message body.
    pub message: String,
}

/// Request payload for `POST /api/v4/reactions`.
#[derive(Debug, Clone, Serialize)]
pub struct AddReactionRequest {
    /// Reacting user UUID.
    pub user_id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Emoji shortcode name without colons (e.g. `"+1"`, `"rocket"`).
    pub emoji_name: String,
}

/// Standard `{ "status": "OK" }` acknowledgement returned by kChat write endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusOkResponse {
    /// Status string (typically `"OK"`).
    pub status: String,
}

fn prop_is_truthy(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(num) => num.as_i64() == Some(1) || num.as_u64() == Some(1),
        Value::String(text) => {
            let trimmed = text.trim();
            trimmed.eq_ignore_ascii_case("true") || trimmed == "1"
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{EPHEMERAL_POST_TYPE, FileInfo, Post, VOICE_POST_TYPE};

    fn post_with_props(props: &serde_json::Value) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000010",
            "channel_id": "00000000-0000-0000-0000-000000000011",
            "user_id": "00000000-0000-0000-0000-000000000012",
            "message": "hello",
            "create_at": 1_765_026_000_000_u64,
            "props": props,
        }))
    }

    #[test]
    fn webhook_and_bot_flags_handle_truthy_and_falsy_variants() -> Result<(), serde_json::Error> {
        for (raw, expected) in [
            (json!("true"), true),
            (json!("TRUE"), true),
            (json!(" 1 "), true),
            (json!(true), true),
            (json!(1), true),
            (json!("false"), false),
            (json!("0"), false),
            (json!(false), false),
            (json!(0), false),
            (json!(null), false),
        ] {
            let webhook = post_with_props(&json!({ "from_webhook": raw }))?;
            assert_eq!(webhook.is_from_webhook(), expected, "from_webhook={raw}");
            assert!(!webhook.is_from_bot());

            let bot = post_with_props(&json!({ "from_bot": raw }))?;
            assert_eq!(bot.is_from_bot(), expected, "from_bot={raw}");
            assert!(!bot.is_from_webhook());
        }
        Ok(())
    }

    #[test]
    fn author_override_prefers_override_username_and_ignores_blank() -> Result<(), serde_json::Error>
    {
        let both = post_with_props(&json!({
            "override_username": "  Grafana Alerting  ",
            "webhook_display_name": "Deploy Hook",
        }))?;
        assert_eq!(both.author_override(), Some("Grafana Alerting"));

        let fallback = post_with_props(&json!({
            "override_username": "   ",
            "webhook_display_name": "Deploy Hook",
        }))?;
        assert_eq!(fallback.author_override(), Some("Deploy Hook"));

        let blank_all = post_with_props(&json!({
            "override_username": "",
            "webhook_display_name": "\t ",
        }))?;
        assert_eq!(blank_all.author_override(), None);

        let absent = post_with_props(&json!({}))?;
        assert_eq!(absent.author_override(), None);
        Ok(())
    }

    #[test]
    fn ephemeral_posts_are_distinguished_from_system_notices() -> Result<(), serde_json::Error> {
        let mut ephemeral = post_with_props(&json!({}))?;
        ephemeral.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        assert!(ephemeral.is_ephemeral());
        assert!(!ephemeral.is_system());

        let mut system = post_with_props(&json!({}))?;
        system.kind = Some("system_join_channel".to_owned());
        assert!(!system.is_ephemeral());
        assert!(system.is_system());

        let regular = post_with_props(&json!({}))?;
        assert!(!regular.is_ephemeral());
        assert!(!regular.is_system());
        Ok(())
    }

    #[test]
    fn voice_post_parses_transcript_segments_and_file() -> Result<(), serde_json::Error> {
        let voice: Post = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000020",
            "channel_id": "00000000-0000-0000-0000-000000000021",
            "user_id": "00000000-0000-0000-0000-000000000022",
            "type": VOICE_POST_TYPE,
            "message": "",
            "create_at": 1_765_026_000_000_u64,
            "metadata": {
                "files": [{
                    "id": "voice-file-1",
                    "name": "voice.ogg",
                    "mime_type": "audio/ogg",
                    "duration": 14.5,
                    "transcript": {
                        "text": "Hello voice world",
                        "segments": [
                            { "start": 0, "end": 1.5, "text": "Hello" },
                            { "start": "1.5", "end": 3.25, "text": null }
                        ]
                    }
                }]
            }
        }))?;
        assert!(voice.is_voice());
        assert!(!voice.is_system());
        let file = voice
            .voice_file()
            .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing voice file")))?;
        assert_eq!(file.id, "voice-file-1");
        assert_eq!(file.duration, Some(14.5));
        let transcript = file
            .transcript
            .as_ref()
            .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing transcript")))?;
        assert_eq!(transcript.text.as_deref(), Some("Hello voice world"));
        assert_eq!(transcript.segments.len(), 2);
        assert_eq!(transcript.segments[0].start, Some(0.0));
        assert_eq!(transcript.segments[1].start, Some(1.5));
        assert_eq!(transcript.segments[1].text, "");

        let mut regular = voice;
        regular.kind = None;
        assert!(!regular.is_voice());
        assert!(regular.voice_file().is_none());
        Ok(())
    }

    #[test]
    fn voice_file_info_handles_php_quirks() -> Result<(), serde_json::Error> {
        let null_transcript: FileInfo = serde_json::from_value(json!({
            "id": "f1", "name": "v.ogg", "duration": null, "transcript": null
        }))?;
        assert_eq!(null_transcript.duration, None);
        assert_eq!(null_transcript.transcript, None);

        let php_empty_array: FileInfo = serde_json::from_value(json!({
            "id": "f2", "name": "v.ogg", "duration": -2, "transcript": []
        }))?;
        assert_eq!(php_empty_array.duration, None);
        assert_eq!(php_empty_array.transcript, None);

        let null_segments: FileInfo = serde_json::from_value(json!({
            "id": "f3", "name": "v.ogg", "duration": 9,
            "transcript": { "text": "ok", "segments": null }
        }))?;
        assert_eq!(null_segments.duration, Some(9.0));
        assert!(
            null_segments
                .transcript
                .is_some_and(|t| t.segments.is_empty())
        );

        let non_empty_array: Result<FileInfo, _> = serde_json::from_value(json!({
            "id": "f4", "name": "v.ogg", "transcript": ["bad"]
        }));
        assert!(non_empty_array.is_err());
        Ok(())
    }

    #[test]
    fn post_priority_and_acknowledgements_accessors_work() -> Result<(), serde_json::Error> {
        use super::PostPriorityLevel;

        let post_id = uuid::Uuid::from_u128(30);
        let ack_user = uuid::Uuid::from_u128(31);
        let urgent: Post = serde_json::from_value(json!({
            "id": post_id,
            "channel_id": "00000000-0000-0000-0000-000000000011",
            "user_id": "00000000-0000-0000-0000-000000000012",
            "message": "urgent outage",
            "create_at": 1_765_026_000_000_u64,
            "metadata": {
                "priority": {
                    "priority": "urgent",
                    "requested_ack": 1,
                    "persistent_notifications": true
                },
                "acknowledgements": [{
                    "user_id": ack_user,
                    "post_id": post_id,
                    "acknowledged_at": 1_765_026_050_000_u64
                }]
            }
        }))?;
        assert_eq!(urgent.priority_level(), PostPriorityLevel::Urgent);
        assert!(urgent.priority().is_some());
        assert!(urgent.requests_acknowledgement());
        assert!(urgent.has_persistent_notifications());
        assert_eq!(urgent.acknowledgements().len(), 1);
        assert_eq!(urgent.acknowledgements()[0].user_id, ack_user);

        let plain = post_with_props(&json!({}))?;
        assert_eq!(plain.priority_level(), PostPriorityLevel::Standard);
        assert!(plain.priority().is_none());
        assert!(!plain.requests_acknowledgement());
        assert!(!plain.has_persistent_notifications());
        assert_eq!(plain.acknowledgements(), []);
        Ok(())
    }

    #[test]
    fn post_original_id_deserializes_uuid_empty_null_and_omitted() -> Result<(), serde_json::Error>
    {
        let parent_id = uuid::Uuid::from_u128(0xdead_beef);
        let with_uuid: Post = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000041",
            "channel_id": "00000000-0000-0000-0000-000000000011",
            "user_id": "00000000-0000-0000-0000-000000000012",
            "original_id": parent_id,
            "message": "older revision",
            "create_at": 1_765_026_000_000_u64,
        }))?;
        assert_eq!(with_uuid.original_id, Some(parent_id));

        let with_empty: Post = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000042",
            "channel_id": "00000000-0000-0000-0000-000000000011",
            "user_id": "00000000-0000-0000-0000-000000000012",
            "original_id": "",
            "message": "live post",
            "create_at": 1_765_026_000_000_u64,
        }))?;
        assert_eq!(with_empty.original_id, None);

        let with_null: Post = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000043",
            "channel_id": "00000000-0000-0000-0000-000000000011",
            "user_id": "00000000-0000-0000-0000-000000000012",
            "original_id": null,
            "message": "live post",
            "create_at": 1_765_026_000_000_u64,
        }))?;
        assert_eq!(with_null.original_id, None);

        let omitted = post_with_props(&json!({}))?;
        assert_eq!(omitted.original_id, None);
        Ok(())
    }

    #[test]
    fn info_card_preserves_markdown_indentation_and_ignores_blank_or_non_string()
    -> Result<(), serde_json::Error> {
        let present = post_with_props(&json!({ "card": "# Incident\n\nDetails" }))?;
        assert_eq!(present.info_card(), Some("# Incident\n\nDetails"));

        let indented = post_with_props(&json!({ "card": "    indented code\n  - item" }))?;
        assert_eq!(indented.info_card(), Some("    indented code\n  - item"));

        for invalid in [
            json!(""),
            json!("   \n\t "),
            json!(null),
            json!(42),
            json!(true),
            json!(["a"]),
            json!({ "text": "nested" }),
        ] {
            let post = post_with_props(&json!({ "card": invalid }))?;
            assert_eq!(post.info_card(), None, "card={invalid}");
        }

        let absent = post_with_props(&json!({}))?;
        assert_eq!(absent.info_card(), None);
        Ok(())
    }
}
