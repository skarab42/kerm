//! Same-workspace kChat permalink extraction combining `metadata.embeds` and message URLs.

use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::post::{PermalinkEmbed, Post};
use uuid::Uuid;

/// Jump target extracted from a [`Post`]'s permalink embeds and same-workspace `/pl/<uuid>` URLs.
#[derive(Debug, Clone)]
pub enum PermalinkTarget {
    /// Target backed by a full [`PermalinkEmbed`] (from server metadata or local cache).
    Embed(Box<PermalinkEmbed>),
    /// Same-workspace `/pl/<uuid>` URL not embedded by the server; requires fetching via `get_post`.
    PostId {
        /// Target post UUID parsed from the permalink path.
        post_id: Uuid,
        /// Original permalink URL from the message body.
        url: String,
    },
}

impl PartialEq for PermalinkTarget {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Embed(lhs), Self::Embed(rhs)) => {
                lhs.post_id == rhs.post_id
                    && lhs.team_name == rhs.team_name
                    && lhs.channel_id == rhs.channel_id
                    && lhs.channel_display_name == rhs.channel_display_name
                    && lhs.channel_type == rhs.channel_type
                    && lhs.post.id == rhs.post.id
                    && lhs.post.channel_id == rhs.post.channel_id
                    && lhs.post.root_id == rhs.post.root_id
                    && lhs.post.message == rhs.post.message
                    && lhs.post.delete_at == rhs.post.delete_at
            }
            (
                Self::PostId {
                    post_id: lhs_id,
                    url: lhs_url,
                },
                Self::PostId {
                    post_id: rhs_id,
                    url: rhs_url,
                },
            ) => lhs_id == rhs_id && lhs_url == rhs_url,
            _ => false,
        }
    }
}

impl Eq for PermalinkTarget {}

/// Extracts all same-workspace permalink jump targets from `post`, preserving message order.
///
/// kChat only populates one `metadata.embeds` entry of `type == "permalink"` per post even when a
/// message contains multiple `/pl/<uuid>` URLs. This function scans `post.message` for
/// `https://<subdomain>.kchat.infomaniak.com/<team>/pl/<uuid>` URLs, prefers an existing
/// [`PermalinkEmbed`] when available, deduplicates by `post_id`, and appends any remaining
/// server-provided embeds in their original order.
#[must_use]
pub fn extract_permalink_targets(post: &Post, subdomain: &str) -> Vec<PermalinkTarget> {
    let mut embeds_by_id: HashMap<Uuid, PermalinkEmbed> = HashMap::new();
    let mut embed_order: Vec<Uuid> = Vec::new();
    for embed in post.permalink_embeds() {
        let post_id = embed.post_id;
        embeds_by_id.entry(post_id).or_insert_with(|| {
            embed_order.push(post_id);
            embed
        });
    }

    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    let trimmed_sub = subdomain.trim();
    if !trimmed_sub.is_empty() {
        let expected_host = format!(
            "{trimmed_sub}.{}",
            kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX
        );
        for (_, url) in kerm_app::find_http_urls(&post.message) {
            if let Some(post_id) = parse_workspace_permalink_post_id(url, &expected_host)
                && seen.insert(post_id)
            {
                let target = embeds_by_id.remove(&post_id).map_or_else(
                    || PermalinkTarget::PostId {
                        post_id,
                        url: url.to_owned(),
                    },
                    |embed| PermalinkTarget::Embed(Box::new(embed)),
                );
                targets.push(target);
            }
        }
    }

    for post_id in embed_order {
        if seen.insert(post_id)
            && let Some(embed) = embeds_by_id.remove(&post_id)
        {
            targets.push(PermalinkTarget::Embed(Box::new(embed)));
        }
    }
    targets
}

/// Parses a same-workspace `https://<subdomain>.kchat.infomaniak.com/<team>/pl/<uuid>` URL
/// and returns the referenced post UUID.
#[must_use]
pub fn parse_same_workspace_permalink(url: &str, subdomain: &str) -> Option<Uuid> {
    let trimmed_sub = subdomain.trim();
    if trimmed_sub.is_empty() {
        return None;
    }
    let expected_host = format!(
        "{trimmed_sub}.{}",
        kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX
    );
    parse_workspace_permalink_post_id(url.trim(), &expected_host)
}

fn parse_workspace_permalink_post_id(url: &str, expected_host: &str) -> Option<Uuid> {
    let rest = url.strip_prefix("https://")?;
    let (host, path_with_query) = rest.split_once('/')?;
    if !host.eq_ignore_ascii_case(expected_host) {
        return None;
    }
    let path = path_with_query
        .split(['?', '#'])
        .next()
        .unwrap_or(path_with_query)
        .trim_end_matches('/');
    let mut segments = path.split('/');
    let team = segments.next()?;
    let pl = segments.next()?;
    let id_str = segments.next()?;
    if team.is_empty() || pl != "pl" || segments.next().is_some() {
        return None;
    }
    let Ok(post_id) = Uuid::parse_str(id_str) else {
        return None;
    };
    Some(post_id)
}
