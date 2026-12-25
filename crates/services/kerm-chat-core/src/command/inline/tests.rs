use std::collections::{HashMap, HashSet};

use kerm_app::{InlineToken, InlineTriggerKind};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    emoji::CustomEmoji,
    user::User,
};
use uuid::Uuid;

use super::{complete_channels, complete_emojis, complete_inline_token, complete_mentions};
use crate::domain::ChannelEntry;

fn make_user(
    id: u128,
    username: &str,
    first: Option<&str>,
    last: Option<&str>,
    nick: Option<&str>,
) -> User {
    User {
        id: Uuid::from_u128(id),
        user_id: None,
        username: username.to_owned(),
        first_name: first.map(str::to_owned),
        last_name: last.map(str::to_owned),
        nickname: nick.map(str::to_owned),
        is_bot: false,
        delete_at: 0,
        public_picture_url: None,
    }
}

#[test]
fn complete_mentions_prioritizes_channel_authors_then_builtins_then_workspace_users() {
    let alice = make_user(1, "alice", Some("Alice"), Some("Martin"), None);
    let bob = make_user(2, "bob", Some("Bob"), Some("Smith"), None);
    let zoe = make_user(3, "zoe", Some("Zoe"), Some("Chen"), None);

    let zoe_id = zoe.id;
    let mut users = HashMap::new();
    users.insert(alice.id, alice);
    users.insert(bob.id, bob);
    users.insert(zoe_id, zoe);

    let authors: HashSet<Uuid> = std::iter::once(zoe_id).collect();
    let empty = complete_mentions("", &users, &authors);
    let labels: Vec<&str> = empty.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["@zoe", "@all", "@channel", "@here", "@alice", "@bob"]
    );
    assert_eq!(empty[0].insert, "@zoe ");
}

#[test]
fn complete_mentions_matches_display_names_sanitizes_and_deduplicates() {
    let jane = make_user(1, "jdoe", Some("Jane"), Some("Doe"), Some("Captain"));
    let dup = make_user(2, "JDOE", None, None, None);
    let dirty = make_user(3, "ev\x1b[31mil", None, None, None);

    let mut users = HashMap::new();
    users.insert(jane.id, jane);
    users.insert(dup.id, dup);
    users.insert(dirty.id, dirty);

    let by_name = complete_mentions("captain", &users, &HashSet::new());
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].label, "@jdoe");
    assert_eq!(by_name[0].insert, "@jdoe ");

    let by_full = complete_mentions("jane", &users, &HashSet::new());
    assert_eq!(by_full.first().map(|c| c.label.as_str()), Some("@jdoe"));

    let sanitized = complete_mentions("ev", &users, &HashSet::new());
    assert_eq!(sanitized.len(), 1);
    assert_eq!(sanitized[0].label, "@evil");
    assert!(!sanitized[0].label.contains('\x1b'));
}

#[test]
fn complete_mentions_matches_unicode_diacritics_bidirectionally_across_all_fields() {
    let rene = make_user(1, "rdupont", Some("René"), Some("Côté"), Some("Héloïse"));
    let francois = make_user(2, "fbernard", Some("François"), Some("Lefèvre"), None);
    let plain = make_user(3, "rene.plain", Some("Rene"), Some("Cote"), Some("Heloise"));

    let mut users = HashMap::new();
    users.insert(rene.id, rene);
    users.insert(francois.id, francois);
    users.insert(plain.id, plain);
    let empty_authors = HashSet::new();

    // Plain ASCII query matches accented first_name, last_name, nickname, and full name
    let by_first = complete_mentions("rene", &users, &empty_authors);
    let by_first_labels: Vec<&str> = by_first.iter().map(|c| c.label.as_str()).collect();
    assert!(by_first_labels.contains(&"@rdupont"));
    assert!(by_first_labels.contains(&"@rene.plain"));

    let by_last = complete_mentions("lefevre", &users, &empty_authors);
    assert_eq!(by_last.first().map(|c| c.label.as_str()), Some("@fbernard"));

    let by_nick = complete_mentions("heloise", &users, &empty_authors);
    let by_nick_labels: Vec<&str> = by_nick.iter().map(|c| c.label.as_str()).collect();
    assert!(by_nick_labels.contains(&"@rdupont"));
    assert!(by_nick_labels.contains(&"@rene.plain"));

    let by_full = complete_mentions("francois", &users, &empty_authors);
    assert_eq!(by_full.first().map(|c| c.label.as_str()), Some("@fbernard"));

    // Accented queries (lowercase and mixed-case) match both accented and plain ASCII fields
    for query in ["rené", "René"] {
        let matched = complete_mentions(query, &users, &empty_authors);
        let labels: Vec<&str> = matched.iter().map(|c| c.label.as_str()).collect();
        assert!(
            labels.contains(&"@rdupont") && labels.contains(&"@rene.plain"),
            "query {query:?} should match both accented and plain users, got {labels:?}"
        );
    }

    let accented_nick = complete_mentions("Héloïse", &users, &empty_authors);
    let accented_nick_labels: Vec<&str> = accented_nick.iter().map(|c| c.label.as_str()).collect();
    assert!(accented_nick_labels.contains(&"@rdupont"));
    assert!(accented_nick_labels.contains(&"@rene.plain"));

    let accented_last = complete_mentions("côté", &users, &empty_authors);
    let accented_last_labels: Vec<&str> = accented_last.iter().map(|c| c.label.as_str()).collect();
    assert!(accented_last_labels.contains(&"@rdupont"));
    assert!(accented_last_labels.contains(&"@rene.plain"));

    let accented_francois = complete_mentions("françois", &users, &empty_authors);
    assert_eq!(
        accented_francois.first().map(|c| c.label.as_str()),
        Some("@fbernard")
    );
}

#[test]
fn complete_emojis_enforces_two_char_threshold_and_ranks_exact_prefix_custom() {
    let custom = vec![
        CustomEmoji {
            id: "1".to_owned(),
            name: "rocket_launch".to_owned(),
        },
        CustomEmoji {
            id: "2".to_owned(),
            name: "bad\x1b[31memoji".to_owned(),
        },
    ];

    assert_eq!(complete_emojis("", &custom), Vec::new());
    assert_eq!(complete_emojis("r", &custom), Vec::new());

    let exact = complete_emojis("rocket", &custom);
    assert_eq!(exact.first().map(|c| c.label.as_str()), Some("🚀 :rocket:"));
    assert_eq!(exact.first().map(|c| c.insert.as_str()), Some(":rocket: "));
    assert!(
        exact
            .iter()
            .any(|c| c.label == ":rocket_launch:" && c.insert == ":rocket_launch: "),
        "expected custom emoji in results: {exact:?}"
    );
    assert!(exact.len() <= 8);

    let sanitized = complete_emojis("bademoji", &custom);
    assert_eq!(
        sanitized.first().map(|c| c.label.as_str()),
        Some(":bademoji:")
    );
    assert!(!sanitized[0].label.contains('\x1b'));
}

#[test]
fn complete_emojis_includes_kchat_system_emojis_and_deduplicates_against_custom() {
    let sys = complete_emojis("kchat", &[]);
    assert_eq!(sys.first().map(|c| c.label.as_str()), Some(":kchat:"));
    assert_eq!(sys.first().map(|c| c.insert.as_str()), Some(":kchat: "));

    let kmeet = complete_emojis("kmeet", &[]);
    assert_eq!(kmeet.first().map(|c| c.label.as_str()), Some(":kmeet:"));

    // Deduplicates case-insensitively when a workspace custom emoji shares a system shortcode.
    let duplicate_custom = vec![CustomEmoji {
        id: "1".to_owned(),
        name: "kchat".to_owned(),
    }];
    let deduped = complete_emojis("kchat", &duplicate_custom);
    assert_eq!(
        deduped.iter().filter(|c| c.insert == ":kchat: ").count(),
        1,
        "expected :kchat: to appear only once, got {deduped:?}"
    );

    // Unicode emojis with overlapping system names keep their Unicode glyph and are not duplicated.
    let cal = complete_emojis("calendar", &[]);
    assert_eq!(
        cal.iter().filter(|c| c.insert == ":calendar: ").count(),
        1,
        "expected :calendar: to appear only once, got {cal:?}"
    );
    assert_eq!(cal.first().map(|c| c.label.as_str()), Some("📆 :calendar:"));
}

fn make_channel_entry(id: u128, kind: ChannelType, slug: &str, display_name: &str) -> ChannelEntry {
    ChannelEntry {
        channel: Channel {
            id: Uuid::from_u128(id),
            team_id: Some(Uuid::from_u128(1)),
            kind,
            display_name: display_name.to_owned(),
            name: slug.to_owned(),
            header: None,
            purpose: None,
            last_post_at: 0,
            last_root_post_at: 0,
            total_msg_count: 0,
            total_msg_count_root: 0,
            creator_id: None,
            delete_at: 0,
        },
        unread: ChannelUnreadSummary::default(),
        label: display_name.to_owned(),
        peer_status: None,
        muted: false,
    }
}

#[test]
fn complete_channels_filters_public_and_private_excludes_dms_and_ranks() {
    let channels = vec![
        make_channel_entry(1, ChannelType::Public, "town-square", "Town Square"),
        make_channel_entry(2, ChannelType::Public, "general", "General"),
        make_channel_entry(3, ChannelType::Private, "dev-ops", "DevOps & Infra"),
        make_channel_entry(4, ChannelType::Direct, "u1__u2", "alice"),
        make_channel_entry(5, ChannelType::Group, "gm-hash", "alice, bob"),
        make_channel_entry(6, ChannelType::Public, "general-chat", "General Chat"),
    ];

    // Bare query lists only public & private channels, sorted alphabetically by slug
    let all = complete_channels("", &channels);
    let labels: Vec<&str> = all.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["🔒 ~dev-ops", "~general", "~general-chat", "~town-square"]
    );
    assert_eq!(all[0].insert, "~dev-ops ");
    assert_eq!(all[0].description.as_deref(), Some("DevOps & Infra"));
    // display_name "General" matches slug "general" case-insensitively -> no redundant description
    assert_eq!(all[1].description, None);
    assert_eq!(all[3].description.as_deref(), Some("Town Square"));

    // Exact match ranks ahead of prefix match
    let matched_general = complete_channels("general", &channels);
    assert_eq!(
        matched_general.first().map(|c| c.label.as_str()),
        Some("~general")
    );
    assert_eq!(
        matched_general.get(1).map(|c| c.label.as_str()),
        Some("~general-chat")
    );

    // Matches by display_name and inserts slug with trailing space
    let infra = complete_channels("infra", &channels);
    assert_eq!(infra.len(), 1);
    assert_eq!(infra[0].label, "🔒 ~dev-ops");
    assert_eq!(infra[0].insert, "~dev-ops ");

    // Dispatches via complete_inline_token
    let dispatched = complete_inline_token(
        InlineToken {
            kind: InlineTriggerKind::Channel,
            start_char: 0,
            end_char: 4,
            query: "dev",
        },
        &HashMap::new(),
        &HashSet::new(),
        &[],
        &channels,
    );
    assert_eq!(
        dispatched.first().map(|c| c.insert.as_str()),
        Some("~dev-ops ")
    );
}
