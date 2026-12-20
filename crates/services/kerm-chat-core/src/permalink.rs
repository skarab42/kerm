//! Local `/pl/<uuid>` permalink embed upgrade and in-app jump-target resolution.

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    post::{PermalinkEmbed, Post},
};
use uuid::Uuid;

pub use crate::attachments::{PermalinkTarget, extract_permalink_targets};
use crate::{domain::ChannelEntry, lookup::channel_display_label, messages::is_deleted_post};

/// Local workspace buffers used to upgrade unembedded `/pl/<uuid>` permalinks without HTTP calls.
#[derive(Debug, Clone, Copy)]
pub struct LocalPermalinkContext<'a> {
    /// Active workspace subdomain (empty if no workspace is active).
    pub subdomain: &'a str,
    /// Posts currently buffered in the active channel stream.
    pub channel_posts: &'a [Post],
    /// Posts currently buffered in the open thread stream (empty if closed).
    pub thread_posts: &'a [Post],
    /// Pre-resolved sidebar channel entries.
    pub channel_entries: &'a [ChannelEntry],
    /// Raw workspace channels.
    pub channels: &'a [Channel],
}

/// Outcome of validating whether a resolved [`Post`] can be jumped to in the active workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedJumpTarget {
    /// Target post is valid and its channel is accessible in the active workspace.
    Post {
        /// Destination channel ID.
        channel_id: Uuid,
        /// Destination post ID.
        post_id: Uuid,
        /// Parent root post ID when jumping to a thread reply.
        root_id: Option<Uuid>,
    },
    /// Target post has been soft-deleted (`delete_at > 0`).
    PostDeleted,
    /// Target post's channel is not present in the active workspace's channel list.
    ChannelUnavailable,
}

/// Execution plan for jumping to a [`PermalinkTarget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermalinkJumpPlan {
    /// Target already had a full post payload and was validated synchronously.
    Resolved(ResolvedJumpTarget),
    /// Target is an unembedded `/pl/<uuid>` URL requiring an asynchronous `get_post` fetch.
    FetchPost {
        /// Target post UUID to fetch from the server.
        post_id: Uuid,
    },
}

/// Builds the canonical Infomaniak kChat permalink URL for `post_id` in `subdomain`.
///
/// Returns `None` if `subdomain` is empty or whitespace-only.
#[must_use]
pub fn build_post_permalink(subdomain: &str, post_id: Uuid) -> Option<String> {
    let trimmed = subdomain.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(format!(
        "https://{trimmed}.{}/{trimmed}/pl/{post_id}",
        kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX
    ))
}

/// Collects all same-workspace permalink targets on `post`, upgrading any unembedded `/pl/<uuid>`
/// target to a [`PermalinkTarget::Embed`] when the referenced post is already cached locally.
#[must_use]
pub fn collect_permalink_targets(
    post: &Post,
    ctx: &LocalPermalinkContext<'_>,
) -> Vec<PermalinkTarget> {
    extract_permalink_targets(post, ctx.subdomain)
        .into_iter()
        .map(|target| match target {
            PermalinkTarget::PostId { post_id, url } => find_local_post(ctx, post_id)
                .map_or(PermalinkTarget::PostId { post_id, url }, |local| {
                    PermalinkTarget::Embed(Box::new(local_post_to_embed(local, ctx)))
                }),
            embed @ PermalinkTarget::Embed(_) => embed,
        })
        .collect()
}

/// Plans an in-app jump for `target`, validating embedded posts against `channels` or requesting
/// an async post fetch for unembedded `/pl/<uuid>` targets.
#[must_use]
pub fn plan_permalink_jump(target: &PermalinkTarget, channels: &[Channel]) -> PermalinkJumpPlan {
    match target {
        PermalinkTarget::Embed(embed) => {
            let channel_id = embed.channel_id.unwrap_or(embed.post.channel_id);
            PermalinkJumpPlan::Resolved(resolve_post_jump_target(channel_id, &embed.post, channels))
        }
        PermalinkTarget::PostId { post_id, .. } => {
            PermalinkJumpPlan::FetchPost { post_id: *post_id }
        }
    }
}

/// Validates whether `post` in `channel_id` can be jumped to within `channels`.
#[must_use]
pub fn resolve_post_jump_target(
    channel_id: Uuid,
    post: &Post,
    channels: &[Channel],
) -> ResolvedJumpTarget {
    if is_deleted_post(post) {
        return ResolvedJumpTarget::PostDeleted;
    }
    if !channels.iter().any(|ch| ch.id == channel_id) {
        return ResolvedJumpTarget::ChannelUnavailable;
    }
    ResolvedJumpTarget::Post {
        channel_id,
        post_id: post.id,
        root_id: post.root_id,
    }
}

/// Constructs an empty placeholder root [`Post`] when opening a thread at a reply before the
/// root post has been fetched into the channel stream.
#[must_use]
pub const fn placeholder_root_post(channel_id: Uuid, root_post_id: Uuid) -> Post {
    Post {
        id: root_post_id,
        channel_id,
        user_id: Uuid::nil(),
        root_id: None,
        message: String::new(),
        kind: None,
        create_at: 0,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: std::collections::BTreeMap::new(),
        metadata: None,
    }
}

fn find_local_post<'a>(ctx: &LocalPermalinkContext<'a>, post_id: Uuid) -> Option<&'a Post> {
    ctx.channel_posts
        .iter()
        .chain(ctx.thread_posts)
        .find(|p| p.id == post_id)
}

fn local_post_to_embed(post: &Post, ctx: &LocalPermalinkContext<'_>) -> PermalinkEmbed {
    let channel_type = ctx
        .channels
        .iter()
        .find(|ch| ch.id == post.channel_id)
        .map(|ch| {
            match ch.kind {
                ChannelType::Public => "O",
                ChannelType::Private => "P",
                ChannelType::Direct => "D",
                ChannelType::Group => "G",
            }
            .to_owned()
        });
    let team_name = (!ctx.subdomain.is_empty()).then(|| ctx.subdomain.to_owned());
    PermalinkEmbed {
        post_id: post.id,
        team_name,
        channel_id: Some(post.channel_id),
        channel_display_name: channel_display_label(
            ctx.channel_entries,
            ctx.channels,
            post.channel_id,
        ),
        channel_type,
        post: post.clone(),
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::{channel::Channel, post::Post};
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        LocalPermalinkContext, PermalinkJumpPlan, PermalinkTarget, ResolvedJumpTarget,
        build_post_permalink, collect_permalink_targets, extract_permalink_targets,
        plan_permalink_jump, resolve_post_jump_target,
    };

    fn make_channel(id: Uuid) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(json!({
            "id": id,
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "name": "general",
            "display_name": "General",
        }))
    }

    fn make_post(id: Uuid, channel_id: Uuid, message: &str) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": id,
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(10),
            "message": message,
            "create_at": 1_000,
        }))
    }

    #[test]
    fn upgrades_local_permalink_url_to_embed_and_plans_jump() -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let target_id = Uuid::from_u128(42);
        let channel = make_channel(ch_id)?;
        let target_post = make_post(target_id, ch_id, "referenced message")?;
        let linker = make_post(
            Uuid::from_u128(43),
            ch_id,
            &format!("See https://acme.kchat.infomaniak.com/team/pl/{target_id}"),
        )?;

        let channels = vec![channel];
        let channel_posts = vec![target_post];
        let ctx = LocalPermalinkContext {
            subdomain: "acme",
            channel_posts: &channel_posts,
            thread_posts: &[],
            channel_entries: &[],
            channels: &channels,
        };

        let targets = collect_permalink_targets(&linker, &ctx);
        assert_eq!(targets.len(), 1);
        let PermalinkTarget::Embed(embed) = &targets[0] else {
            assert!(matches!(targets[0], PermalinkTarget::Embed(_)));
            return Ok(());
        };
        assert_eq!(embed.post_id, target_id);
        assert_eq!(embed.channel_display_name.as_deref(), Some("General"));
        assert_eq!(embed.channel_type.as_deref(), Some("O"));

        assert_eq!(
            plan_permalink_jump(&targets[0], &channels),
            PermalinkJumpPlan::Resolved(ResolvedJumpTarget::Post {
                channel_id: ch_id,
                post_id: target_id,
                root_id: None,
            })
        );
        Ok(())
    }

    #[test]
    fn resolve_post_jump_target_detects_deleted_and_missing_channel()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let other_ch = Uuid::from_u128(2);
        let channels = vec![make_channel(ch_id)?];
        let mut post = make_post(Uuid::from_u128(50), other_ch, "hi")?;

        assert_eq!(
            resolve_post_jump_target(other_ch, &post, &channels),
            ResolvedJumpTarget::ChannelUnavailable
        );

        post.delete_at = Some(100);
        assert_eq!(
            resolve_post_jump_target(ch_id, &post, &channels),
            ResolvedJumpTarget::PostDeleted
        );
        Ok(())
    }

    #[test]
    fn build_post_permalink_trims_subdomain_and_rejects_empty() {
        let post_id = Uuid::from_u128(77);
        assert_eq!(build_post_permalink("", post_id), None);
        assert_eq!(build_post_permalink("   \t\n  ", post_id), None);
        assert_eq!(
            build_post_permalink("  acme  ", post_id),
            Some(format!(
                "https://acme.kchat.infomaniak.com/acme/pl/{post_id}"
            ))
        );
    }

    #[test]
    fn build_post_permalink_round_trips_with_extract_permalink_targets()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let target_id = Uuid::from_u128(88);
        let url = build_post_permalink("acme", target_id);
        assert!(url.is_some());
        let Some(url) = url else {
            return Ok(());
        };
        let post = make_post(Uuid::from_u128(89), ch_id, &format!("Check {url}"))?;
        let targets = extract_permalink_targets(&post, "acme");
        assert_eq!(
            targets,
            vec![PermalinkTarget::PostId {
                post_id: target_id,
                url,
            }]
        );
        Ok(())
    }
}
