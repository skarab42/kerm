//! Internal kChat permalink preview embeds stored in `Post.metadata.embeds` (`type == "permalink"`).

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::post::{Post, PostEmbed};
use crate::quirks::optional_uuid;

/// Embedded permission-checked post preview inside a `type == "permalink"` [`PostEmbed`].
#[derive(Debug, Clone)]
pub struct PermalinkEmbed {
    /// Referenced post UUID (from `data.post_id`, falling back to `data.post.id`).
    pub post_id: Uuid,
    /// Workspace subdomain/team slug where the referenced post lives.
    pub team_name: Option<String>,
    /// Referenced channel UUID, if provided.
    pub channel_id: Option<Uuid>,
    /// Human-readable channel display name, if provided.
    pub channel_display_name: Option<String>,
    /// Channel type code (`"O"`, `"P"`, `"D"`, `"G"`), if provided.
    pub channel_type: Option<String>,
    /// Full permission-checked referenced [`Post`].
    pub post: Post,
}

#[derive(Debug, Deserialize)]
struct RawPermalinkData {
    #[serde(default, deserialize_with = "optional_uuid")]
    post_id: Option<Uuid>,
    #[serde(default)]
    team_name: Option<String>,
    #[serde(default, deserialize_with = "optional_uuid")]
    channel_id: Option<Uuid>,
    #[serde(default)]
    channel_display_name: Option<String>,
    #[serde(default)]
    channel_type: Option<String>,
    #[serde(default)]
    post: Option<Post>,
}

/// Parses `type == "permalink"` entries from `PostMetadata::embeds`, logging and skipping
/// redacted (missing/null `post`) or malformed entries defensively.
#[must_use]
pub(crate) fn parse_permalink_embeds(embeds: &[PostEmbed]) -> Vec<PermalinkEmbed> {
    embeds
        .iter()
        .filter(|embed| embed.kind == "permalink")
        .filter_map(parse_permalink_embed)
        .collect()
}

fn parse_permalink_embed(embed: &PostEmbed) -> Option<PermalinkEmbed> {
    let map: serde_json::Map<String, Value> = embed
        .data
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let raw: RawPermalinkData = match serde_json::from_value(Value::Object(map)) {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::debug!(%error, "ignoring malformed permalink embed");
            return None;
        }
    };
    let Some(post) = raw.post else {
        tracing::debug!(
            post_id = ?raw.post_id,
            "ignoring permalink embed without embedded post"
        );
        return None;
    };
    let post_id = raw.post_id.unwrap_or(post.id);
    Some(PermalinkEmbed {
        post_id,
        team_name: non_empty_owned(raw.team_name),
        channel_id: raw.channel_id,
        channel_display_name: non_empty_owned(raw.channel_display_name),
        channel_type: non_empty_owned(raw.channel_type),
        post,
    })
}

fn non_empty_owned(raw: Option<String>) -> Option<String> {
    raw.map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use crate::models::post::Post;

    fn post_with_embeds(embeds: &serde_json::Value) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": "01a264c6-9122-717d-8229-26dcf47fa400",
            "channel_id": "01a1c070-232d-71e6-b72e-dc46f0198011",
            "user_id": "01a0cca8-3eca-71d8-b03d-142e3acbd84a",
            "message": "See https://sebastien-mischler.kchat.infomaniak.com/sebastien-mischler/pl/01a264c6-9122-717d-8229-26dcf47fa4be",
            "create_at": 1_796_987_100_000_u64,
            "metadata": { "embeds": embeds }
        }))
    }

    fn live_kchat_permalink_embed_json() -> serde_json::Value {
        json!({
            "type": "permalink",
            "data": {
                "post_id": "01a264c6-9122-717d-8229-26dcf47fa4be",
                "team_name": "sebastien-mischler",
                "channel_id": "01a1c070-232d-71e6-b72e-dc46f0198011",
                "channel_display_name": "Test Kompanion",
                "channel_type": "O",
                "post": {
                    "id": "01a264c6-9122-717d-8229-26dcf47fa4be",
                    "create_at": 1_796_987_064_611_u64,
                    "update_at": 1_796_987_064_611_u64,
                    "delete_at": 0,
                    "user_id": "01a0cca8-3eca-71d8-b03d-142e3acbd84a",
                    "channel_id": "01a1c070-232d-71e6-b72e-dc46f0198011",
                    "root_id": "",
                    "message": "✅ Release **v0.2.0** deployed to `production` (commit `ceb0c42`).",
                    "type": "",
                    "props": {
                        "override_username": "deploy-bot",
                        "webhook_display_name": "Deploy Hook",
                        "attachments": [],
                        "from_webhook": "true"
                    },
                    "metadata": {
                        "embeds": [{ "type": "message_attachment" }],
                        "files": [],
                        "reactions": []
                    },
                    "file_ids": null,
                    "edit_at": 0,
                    "is_pinned": false,
                    "reply_count": 0
                }
            }
        })
    }

    #[test]
    fn parses_live_kchat_permalink_embed_with_webhook_post() -> Result<(), serde_json::Error> {
        let post = post_with_embeds(&json!([live_kchat_permalink_embed_json()]))?;

        let embeds = post.permalink_embeds();
        assert_eq!(embeds.len(), 1);
        let embed = &embeds[0];
        assert_eq!(
            embed.post_id.to_string(),
            "01a264c6-9122-717d-8229-26dcf47fa4be"
        );
        assert_eq!(embed.team_name.as_deref(), Some("sebastien-mischler"));
        assert_eq!(
            embed.channel_id.map(|id| id.to_string()).as_deref(),
            Some("01a1c070-232d-71e6-b72e-dc46f0198011")
        );
        assert_eq!(
            embed.channel_display_name.as_deref(),
            Some("Test Kompanion")
        );
        assert_eq!(embed.channel_type.as_deref(), Some("O"));
        assert!(embed.post.is_from_webhook());
        assert_eq!(embed.post.author_override(), Some("deploy-bot"));
        assert_eq!(
            embed.post.message,
            "✅ Release **v0.2.0** deployed to `production` (commit `ceb0c42`)."
        );
        Ok(())
    }

    #[test]
    fn falls_back_to_embedded_post_id_when_outer_post_id_is_missing_or_empty()
    -> Result<(), serde_json::Error> {
        let quoted_id = Uuid::from_u128(42);
        let post = post_with_embeds(&json!([{
            "type": "permalink",
            "data": {
                "post_id": "",
                "channel_id": "",
                "channel_display_name": "   ",
                "post": {
                    "id": quoted_id,
                    "channel_id": Uuid::from_u128(43),
                    "user_id": Uuid::from_u128(44),
                    "message": "Quoted body",
                    "create_at": 1_700_000_000_000_u64
                }
            }
        }]))?;

        let embeds = post.permalink_embeds();
        assert_eq!(embeds.len(), 1);
        assert_eq!(embeds[0].post_id, quoted_id);
        assert_eq!(embeds[0].channel_id, None);
        assert_eq!(embeds[0].channel_display_name, None);
        Ok(())
    }

    #[test]
    fn skips_redacted_malformed_and_non_permalink_embeds() -> Result<(), serde_json::Error> {
        let valid_id = Uuid::from_u128(77);
        let post = post_with_embeds(&json!([
            {
                "type": "opengraph",
                "url": "https://example.com",
                "data": { "title": "Not a permalink" }
            },
            {
                "type": "permalink",
                "data": {
                    "post_id": Uuid::from_u128(1),
                    "post": null
                }
            },
            {
                "type": "permalink",
                "data": {
                    "post_id": Uuid::from_u128(2)
                }
            },
            {
                "type": "permalink",
                "data": {
                    "post_id": "not-a-uuid",
                    "post": "malformed"
                }
            },
            {
                "type": "permalink",
                "data": {
                    "post_id": valid_id,
                    "channel_display_name": "general",
                    "channel_type": "O",
                    "post": {
                        "id": valid_id,
                        "channel_id": Uuid::from_u128(88),
                        "user_id": Uuid::from_u128(99),
                        "message": "Recovered valid permalink",
                        "create_at": 1_700_000_000_000_u64
                    }
                }
            }
        ]))?;

        let embeds = post.permalink_embeds();
        assert_eq!(embeds.len(), 1);
        assert_eq!(embeds[0].post_id, valid_id);
        assert_eq!(embeds[0].post.message, "Recovered valid permalink");
        Ok(())
    }
}
