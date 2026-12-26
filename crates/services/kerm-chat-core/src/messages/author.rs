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
        && post.priority_level().is_standard()
        && last_author.is_some_and(|prev| {
            let is_bot = post_is_bot(post, me, users);
            let author_override = is_bot.then(|| post.author_override()).flatten();
            prev.user_id == post.user_id
                && prev.author_override.as_deref() == author_override
                && prev.is_bot == is_bot
                && post.create_at.saturating_sub(prev.create_at) <= AUTHOR_GROUP_WINDOW_MS
        })
}

/// Classification of a post's author identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorKind {
    /// Regular human user account.
    User,
    /// Bot account, webhook, or bot integration.
    Bot,
    /// System-generated ephemeral reply (not tied to a user or bot identity).
    System,
}

/// Locale-agnostic resolved author identity for a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAuthor {
    /// Display-sanitized author label, or `None` for system ephemeral replies or uncached users.
    pub name: Option<String>,
    /// Classification of the resolved author (`User`, `Bot`, or `System`).
    pub kind: AuthorKind,
}

/// Returns `true` if `post` originates from a webhook, bot integration, or bot user account.
#[must_use]
pub fn post_is_bot<S: BuildHasher>(
    post: &Post,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> bool {
    if post.is_from_integration() {
        return true;
    }
    if let Some(current) = me
        && current.id == post.user_id
    {
        return current.is_bot;
    }
    users.get(&post.user_id).is_some_and(|u| u.is_bot)
}

/// Resolves a post's display-sanitized author name (when known) and author classification.
#[must_use]
pub fn resolve_author<S: BuildHasher>(
    post: &Post,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> ResolvedAuthor {
    let is_bot = post_is_bot(post, me, users);
    if post.is_ephemeral() && !is_bot {
        return ResolvedAuthor {
            name: None,
            kind: AuthorKind::System,
        };
    }
    let user_label = if let Some(current) = me
        && current.id == post.user_id
    {
        Some(current.display_label())
    } else {
        users.get(&post.user_id).map(User::display_label)
    };
    let name = is_bot
        .then(|| post.author_override())
        .flatten()
        .or(user_label)
        .map(sanitize_display_text);
    let kind = if is_bot {
        AuthorKind::Bot
    } else {
        AuthorKind::User
    };
    ResolvedAuthor { name, kind }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kerm_chat_api::models::{
        post::{EPHEMERAL_POST_TYPE, Post},
        user::{CurrentUser, User},
    };
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        AUTHOR_GROUP_WINDOW_MS, AuthorGroupKey, AuthorKind, is_same_author_group, post_is_bot,
        resolve_author,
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

    fn sample_user(id: Uuid, username: &str, is_bot: bool) -> User {
        User {
            id,
            user_id: None,
            username: username.to_owned(),
            first_name: None,
            last_name: None,
            nickname: None,
            is_bot,
            delete_at: 0,
            public_picture_url: None,
        }
    }

    #[test]
    fn groups_same_author_within_five_minutes_and_splits_bots_and_timeouts()
    -> Result<(), serde_json::Error> {
        let uid = Uuid::from_u128(1);
        let mut users = HashMap::new();
        users.insert(uid, sample_user(uid, "alice", false));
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
        let human = resolve_author(&p1, None, &users);
        assert_eq!(human.name.as_deref(), Some("alice"));
        assert_eq!(human.kind, AuthorKind::User);

        assert!(post_is_bot(&webhook, None, &users));
        let resolved = resolve_author(&webhook, None, &users);
        assert_eq!(resolved.name.as_deref(), Some("Grafana"));
        assert_eq!(resolved.kind, AuthorKind::Bot);
        Ok(())
    }

    #[test]
    fn resolves_bot_account_and_bot_ephemeral_as_bot() -> Result<(), serde_json::Error> {
        let bot_uid = Uuid::from_u128(2);
        let mut users = HashMap::new();
        users.insert(bot_uid, sample_user(bot_uid, "helper-bot", true));

        let bot_post = sample_post(20, bot_uid, 1_000)?;
        assert!(post_is_bot(&bot_post, None, &users));
        let resolved_bot = resolve_author(&bot_post, None, &users);
        assert_eq!(resolved_bot.name.as_deref(), Some("helper-bot"));
        assert_eq!(resolved_bot.kind, AuthorKind::Bot);

        let webhook_eph: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(21),
            "channel_id": Uuid::from_u128(100),
            "user_id": Uuid::nil(),
            "message": "Deployment started",
            "type": EPHEMERAL_POST_TYPE,
            "create_at": 2_000_u64,
            "props": {
                "from_bot": "true",
                "override_username": "DeployBot"
            }
        }))?;
        assert!(post_is_bot(&webhook_eph, None, &users));
        let resolved_eph = resolve_author(&webhook_eph, None, &users);
        assert_eq!(resolved_eph.name.as_deref(), Some("DeployBot"));
        assert_eq!(resolved_eph.kind, AuthorKind::Bot);
        Ok(())
    }

    #[test]
    fn ephemeral_posts_never_group_and_non_bot_ephemerals_resolve_as_system()
    -> Result<(), serde_json::Error> {
        let me_uid = Uuid::from_u128(1);
        let me: CurrentUser = serde_json::from_value(json!({
            "id": me_uid,
            "user_id": 42,
            "username": "alice",
        }))?;
        let mut users = HashMap::new();
        users.insert(me_uid, sample_user(me_uid, "alice", false));

        let regular = sample_post(10, me_uid, 1_000)?;
        let key = AuthorGroupKey::from_post(&regular, Some(&me), &users);
        assert!(key.is_some());

        let mut eph_self = sample_post(11, me_uid, 1_500)?;
        eph_self.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        assert_eq!(
            AuthorGroupKey::from_post(&eph_self, Some(&me), &users),
            None
        );
        assert!(!is_same_author_group(
            &eph_self,
            key.as_ref(),
            Some(&me),
            &users
        ));
        assert!(!post_is_bot(&eph_self, Some(&me), &users));
        let resolved_self = resolve_author(&eph_self, Some(&me), &users);
        assert_eq!(resolved_self.name, None);
        assert_eq!(resolved_self.kind, AuthorKind::System);

        let mut eph_nil = sample_post(12, Uuid::nil(), 2_000)?;
        eph_nil.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        assert_eq!(AuthorGroupKey::from_post(&eph_nil, Some(&me), &users), None);
        assert!(!post_is_bot(&eph_nil, Some(&me), &users));
        let resolved_nil = resolve_author(&eph_nil, Some(&me), &users);
        assert_eq!(resolved_nil.name, None);
        assert_eq!(resolved_nil.kind, AuthorKind::System);
        Ok(())
    }

    #[test]
    fn non_standard_priority_posts_never_group_with_previous_post() -> Result<(), serde_json::Error>
    {
        let uid = Uuid::from_u128(1);
        let mut users = HashMap::new();
        users.insert(uid, sample_user(uid, "alice", false));
        let p1 = sample_post(10, uid, 1_000_000)?;
        let key = AuthorGroupKey::from_post(&p1, None, &users);

        for level in ["important", "urgent"] {
            let priority_post: Post = serde_json::from_value(json!({
                "id": Uuid::from_u128(11),
                "channel_id": Uuid::from_u128(100),
                "user_id": uid,
                "message": "heads up",
                "create_at": 1_001_000_u64,
                "metadata": {
                    "priority": { "priority": level }
                }
            }))?;
            assert!(
                !is_same_author_group(&priority_post, key.as_ref(), None, &users),
                "expected {level} post not to group with previous post"
            );
        }
        Ok(())
    }
}
