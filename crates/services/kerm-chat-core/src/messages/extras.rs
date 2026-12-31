//! Renderable post-extras detection and UI-agnostic webhook attachment color parsing.

use kerm_app::Rgb;
use kerm_chat_api::models::post::{MessageAttachment, Post};

use crate::attachments::{attachment_image_url, extract_markdown_images, parse_embed};

/// UI-agnostic Mattermost/Slack attachment bar color token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentColor {
    /// Semantic `"good"` / `"#good"` color (success / online).
    Good,
    /// Semantic `"warning"` / `"#warning"` color (caution / away).
    Warning,
    /// Semantic `"danger"` / `"#danger"` color (error / alert).
    Danger,
    /// Explicit `#RRGGBB` or `#RGB` sRGB color.
    Rgb(Rgb),
    /// Fallback when the color is missing or invalid.
    Default,
}

/// Returns `true` when `attachment` has at least one renderable field, fallback, or valid image.
#[must_use]
pub fn attachment_is_renderable(attachment: &MessageAttachment) -> bool {
    attachment.has_rich_content()
        || attachment
            .fallback
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || attachment_image_url(attachment).is_some()
}

/// Returns `true` when `post` is a voice or email-attachment post, carries an RHS info card
/// (`props.card`), or has at least one renderable attachment, permalink, file, embed, or
/// acknowledgement row.
#[must_use]
pub fn post_has_renderable_extras(post: &Post) -> bool {
    post.is_voice()
        || post.is_mail_attachment()
        || post.info_card().is_some()
        || post.requests_acknowledgement()
        || !post.acknowledgements().is_empty()
        || post
            .message_attachments()
            .iter()
            .any(attachment_is_renderable)
        || !post.permalink_embeds().is_empty()
        || !extract_markdown_images(post).is_empty()
        || post.metadata.as_ref().is_some_and(|meta| {
            !meta.files.is_empty()
                || meta
                    .embeds
                    .iter()
                    .any(|embed| embed.kind != "permalink" && parse_embed(embed).title.is_some())
        })
}

/// Parses a Mattermost/Slack attachment color string (`#RRGGBB`, `#RGB`, `good`, `warning`,
/// `danger`, including kChat's `#`-prefixed `#good`/`#warning`/`#danger` quirk) into an
/// [`AttachmentColor`].
#[must_use]
pub fn parse_attachment_color(raw: Option<&str>) -> AttachmentColor {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return AttachmentColor::Default;
    };
    let named = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if named.eq_ignore_ascii_case("good") {
        return AttachmentColor::Good;
    }
    if named.eq_ignore_ascii_case("warning") {
        return AttachmentColor::Warning;
    }
    if named.eq_ignore_ascii_case("danger") {
        return AttachmentColor::Danger;
    }
    parse_hex_rgb(trimmed).map_or(AttachmentColor::Default, AttachmentColor::Rgb)
}

fn parse_hex_rgb(raw: &str) -> Option<Rgb> {
    let bytes = raw.strip_prefix('#')?.as_bytes();
    match bytes {
        [r1, r2, g1, g2, b1, b2] => Some(Rgb::new(
            hex_byte(*r1, *r2)?,
            hex_byte(*g1, *g2)?,
            hex_byte(*b1, *b2)?,
        )),
        [r, g, b] => Some(Rgb::new(
            hex_nibble(*r)? * 17,
            hex_nibble(*g)? * 17,
            hex_nibble(*b)? * 17,
        )),
        _ => None,
    }
}

const fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    match (hex_nibble(hi), hex_nibble(lo)) {
        (Some(h), Some(l)) => Some((h << 4) | l),
        _ => None,
    }
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use kerm_app::Rgb;
    use kerm_chat_api::models::post::Post;

    use super::{
        AttachmentColor, attachment_is_renderable, parse_attachment_color,
        post_has_renderable_extras,
    };

    #[test]
    fn parse_attachment_color_handles_hex_named_and_invalid_inputs() {
        assert_eq!(
            parse_attachment_color(Some("#D63232")),
            AttachmentColor::Rgb(Rgb::new(0xD6, 0x32, 0x32))
        );
        assert_eq!(
            parse_attachment_color(Some("#0f8")),
            AttachmentColor::Rgb(Rgb::new(0x00, 0xFF, 0x88))
        );
        assert_eq!(parse_attachment_color(Some("GOOD")), AttachmentColor::Good);
        assert_eq!(parse_attachment_color(Some("#good")), AttachmentColor::Good);
        assert_eq!(
            parse_attachment_color(Some("warning")),
            AttachmentColor::Warning
        );
        assert_eq!(
            parse_attachment_color(Some("#warning")),
            AttachmentColor::Warning
        );
        assert_eq!(
            parse_attachment_color(Some("danger")),
            AttachmentColor::Danger
        );
        assert_eq!(
            parse_attachment_color(Some("#danger")),
            AttachmentColor::Danger
        );
        assert_eq!(
            parse_attachment_color(Some("not-a-color")),
            AttachmentColor::Default
        );
        assert_eq!(parse_attachment_color(None), AttachmentColor::Default);
    }

    #[test]
    fn non_renderable_attachments_are_ignored() -> Result<(), serde_json::Error> {
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(60),
            "channel_id": uuid::Uuid::from_u128(61),
            "user_id": uuid::Uuid::from_u128(62),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": {
                "attachments": [
                    {},
                    { "image_url": "javascript:alert(1)" }
                ]
            }
        }))?;
        assert!(
            post.message_attachments()
                .iter()
                .all(|att| !attachment_is_renderable(att))
        );
        assert!(!post_has_renderable_extras(&post));
        Ok(())
    }

    #[test]
    fn voice_posts_count_as_renderable_extras_even_without_files() -> Result<(), serde_json::Error>
    {
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(63),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "type": kerm_chat_api::models::post::VOICE_POST_TYPE,
            "message": "",
            "create_at": 1_700_000_000_000_u64,
        }))?;
        assert!(post_has_renderable_extras(&post));
        Ok(())
    }

    #[test]
    fn mail_attachment_posts_count_as_renderable_extras_even_without_message_or_files()
    -> Result<(), serde_json::Error> {
        let with_props: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(66),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "type": kerm_chat_api::models::post::MAIL_ATTACHMENT_POST_TYPE,
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": {
                "mail_attachment": {
                    "from": "alice@example.com",
                    "subject": "Quarterly report"
                }
            }
        }))?;
        assert!(post_has_renderable_extras(&with_props));

        let empty_props: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(67),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "type": kerm_chat_api::models::post::MAIL_ATTACHMENT_POST_TYPE,
            "message": "",
            "create_at": 1_700_000_000_000_u64,
        }))?;
        assert!(post_has_renderable_extras(&empty_props));
        Ok(())
    }

    #[test]
    fn info_card_posts_count_as_renderable_extras_even_with_empty_message()
    -> Result<(), serde_json::Error> {
        let with_card: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(68),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": {
                "card": "### Runbook\nCheck logs."
            }
        }))?;
        assert!(post_has_renderable_extras(&with_card));

        let blank_card: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(69),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": {
                "card": "   \n\t "
            }
        }))?;
        assert!(!post_has_renderable_extras(&blank_card));
        Ok(())
    }

    #[test]
    fn image_embed_only_post_counts_as_renderable_extras() -> Result<(), serde_json::Error> {
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(70),
            "channel_id": uuid::Uuid::from_u128(64),
            "user_id": uuid::Uuid::from_u128(65),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "embeds": [{ "type": "image", "url": "https://cdn.example.com/only.png" }]
            }
        }))?;
        assert!(post_has_renderable_extras(&post));
        Ok(())
    }
}
