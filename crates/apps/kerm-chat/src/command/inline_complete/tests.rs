use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::{emoji::CustomEmoji, user::User};
use uuid::Uuid;

use super::{complete_emojis, complete_mentions};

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
