//! Author grouping (5-minute window), bot detection, and locale-agnostic author resolution.

use std::{collections::HashMap, hash::BuildHasher};

use kerm_app::sanitize_display_text;
use kerm_chat_api::models::{
    post::Post,
    user::{CurrentUser, User},
};
use uuid::Uuid;

/// Maximum gap (5 minutes) to group consecutive messages from the same author under one header.
pub const AUTHOR_GROUP_WINDOW_MS: u64 = 5 * 60 * 1_000;

/// Identity + timestamp of the previous rendered post used for 5-minute author grouping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorGroupKey {
    user_id: Uuid,
    author_override: Option<String>,
    is_bot: bool,
    create_at: u64,
}

impl AuthorGroupKey {
    /// Builds a grouping key for `post`, returning `None` for system notices and ephemeral posts.
    #[must_use]
    pub fn from_post<S: BuildHasher>(
        post: &Post,
        me: Option<&CurrentUser>,
        users: &HashMap<Uuid, User, S>,
    ) -> Option<Self> {
        (!(post.is_system() || post.is_ephemeral())).then(|| {
            let is_bot = post_is_bot(post, me, users);
            Self {
                user_id: post.user_id,
                author_override: is_bot
                    .then(|| post.author_override())
                    .flatten()
                    .map(str::to_owned),
                is_bot,
                create_at: post.create_at,
            }
        })
    }
}

/// Returns `true` if `post` should be visually grouped under `last_author`'s header.
#[must_use]
pub fn is_same_author_group<S: BuildHasher>(
    post: &Post,
    last_author: Option<&AuthorGroupKey>,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> bool {
    !post.is_system()
        && !post.is_ephemeral()
        && last_author.is_some_and(|prev| {
            let is_bot = post_is_bot(post, me, users);
            let author_override = is_bot.then(|| post.author_override()).flatten();
            prev.user_id == post.user_id
                && prev.author_override.as_deref() == author_override
                && prev.is_bot == is_bot
                && post.create_at.saturating_sub(prev.create_at) <= AUTHOR_GROUP_WINDOW_MS
        })
}

/// Locale-agnostic resolved author identity for a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAuthor {
    /// Display-sanitized author label, or `None` when the user profile is not cached.
    pub name: Option<String>,
    /// `true` when the post originates from a webhook, bot integration, or bot account.
    pub is_bot: bool,
}

/// Returns `true` if `post` originates from a webhook, bot integration, or bot user account.
#[must_use]
pub fn post_is_bot<S: BuildHasher>(
    post: &Post,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> bool {
    if post.is_from_integration() || (post.is_ephemeral() && post.user_id.is_nil()) {
        return true;
    }
    if let Some(current) = me
        && current.id == post.user_id
    {
        return current.is_bot;
    }
    users.get(&post.user_id).is_some_and(|u| u.is_bot)
}

/// Resolves a post's display-sanitized author name (when known) and bot badge flag.
#[must_use]
pub fn resolve_author<S: BuildHasher>(
    post: &Post,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> ResolvedAuthor {
    let user_label = if let Some(current) = me
        && current.id == post.user_id
    {
        Some(current.display_label())
    } else {
        users.get(&post.user_id).map(User::display_label)
    };
    let is_bot = post_is_bot(post, me, users);
    let name = is_bot
        .then(|| post.author_override())
        .flatten()
        .or(user_label)
        .map(sanitize_display_text);
    ResolvedAuthor { name, is_bot }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kerm_chat_api::models::{
        post::{EPHEMERAL_POST_TYPE, Post},
        user::User,
    };
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        AUTHOR_GROUP_WINDOW_MS, AuthorGroupKey, is_same_author_group, post_is_bot, resolve_author,
    };

    fn sample_post(id: u128, uid: Uuid, create_at: u64) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id),
            "channel_id": Uuid::from_u128(100),
            "user_id": uid,
            "message": "msg",
            "create_at": create_at,
        }))
    }

    #[test]
    fn groups_same_author_within_five_minutes_and_splits_bots_and_timeouts()
    -> Result<(), serde_json::Error> {
        let uid = Uuid::from_u128(1);
        let mut users = HashMap::new();
        users.insert(
            uid,
            User {
                id: uid,
                user_id: None,
                username: "alice".to_owned(),
                first_name: None,
                last_name: None,
                nickname: None,
                is_bot: false,
                delete_at: 0,
                public_picture_url: None,
            },
        );
        let p1 = sample_post(10, uid, 1_000_000)?;
        let p2 = sample_post(11, uid, 1_000_000 + AUTHOR_GROUP_WINDOW_MS)?;
        let p3 = sample_post(12, uid, 1_000_000 + AUTHOR_GROUP_WINDOW_MS + 1)?;
        let webhook: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(13),
            "channel_id": Uuid::from_u128(100),
            "user_id": uid,
            "message": "alert",
            "create_at": 1_001_000_u64,
            "props": {
                "from_webhook": "true",
                "override_username": "Grafana"
            }
        }))?;

        let key = AuthorGroupKey::from_post(&p1, None, &users);
        assert!(is_same_author_group(&p2, key.as_ref(), None, &users));
        assert!(!is_same_author_group(&p3, key.as_ref(), None, &users));
        assert!(!is_same_author_group(&webhook, key.as_ref(), None, &users));

        assert!(!post_is_bot(&p1, None, &users));
        assert!(post_is_bot(&webhook, None, &users));
        let resolved = resolve_author(&webhook, None, &users);
        assert_eq!(resolved.name.as_deref(), Some("Grafana"));
        assert!(resolved.is_bot);
        Ok(())
    }

    #[test]
    fn ephemeral_posts_never_group_and_nil_author_resolves_as_anonymous_bot()
    -> Result<(), serde_json::Error> {
        let uid = Uuid::from_u128(1);
        let users = HashMap::new();
        let regular = sample_post(10, uid, 1_000)?;
        let key = AuthorGroupKey::from_post(&regular, None, &users);
        assert!(key.is_some());

        let mut eph_user = sample_post(11, uid, 1_500)?;
        eph_user.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        assert_eq!(AuthorGroupKey::from_post(&eph_user, None, &users), None);
        assert!(!is_same_author_group(&eph_user, key.as_ref(), None, &users));

        let mut eph_nil = sample_post(12, Uuid::nil(), 2_000)?;
        eph_nil.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        assert_eq!(AuthorGroupKey::from_post(&eph_nil, None, &users), None);
        assert!(post_is_bot(&eph_nil, None, &users));
        let resolved = resolve_author(&eph_nil, None, &users);
        assert_eq!(resolved.name, None);
        assert!(resolved.is_bot);
        Ok(())
    }
}
