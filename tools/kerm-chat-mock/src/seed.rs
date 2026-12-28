//! Deterministic curated demo workspace (`acme` — "Acme Engineering").

mod channels;
mod extras;
mod misc_posts;
mod posts;

use std::collections::{BTreeMap, HashSet};

use kerm_chat_api::models::user::PresenceState;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::store::{MockState, StatusRecord, UserRecord};

pub(crate) const BASE_TS_MS: u64 = 1_774_521_000_000;
pub(crate) const TEAM_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0001);

pub(crate) const USER_ALEX: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0101);
pub(crate) const USER_ALICE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0102);
pub(crate) const USER_BOB: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0103);
pub(crate) const USER_CHARLIE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0104);
pub(crate) const USER_DANA: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0105);
pub(crate) const USER_CI_BOT: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0106);

pub(crate) const CH_GENERAL: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0201);
pub(crate) const CH_DEV: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0202);
pub(crate) const CH_OPS: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0203);
pub(crate) const CH_RANDOM: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0204);
pub(crate) const CH_DESIGN: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0205);
pub(crate) const CH_DM_ALICE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0211);
pub(crate) const CH_DM_BOB: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0212);
pub(crate) const CH_DM_CHARLIE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0213);

pub(crate) fn build_mock_state() -> MockState {
    let users = seed_users();
    let statuses = seed_statuses();
    let seeded_posts = posts::seed_posts();
    let (mut channels, members) = channels::seed_channels_and_members(&seeded_posts);
    extras::seed_unjoined_and_archived_channels(&mut channels);
    let (categories, category_order) = channels::seed_categories();
    let threads = channels::seed_threads(&seeded_posts);
    let flagged_posts = HashSet::from([posts::POST_GENERAL_SAVED]);

    MockState {
        team_id: TEAM_ID,
        team_name: "acme".to_owned(),
        team_display_name: "Acme Engineering".to_owned(),
        me_id: USER_ALEX,
        users,
        statuses,
        channels,
        members,
        channel_roster: extras::seed_channel_rosters(),
        channel_groups: extras::seed_channel_groups(),
        pending_guests: extras::seed_pending_guests(),
        categories,
        category_order,
        posts: seeded_posts,
        post_edit_history: posts::seed_post_edit_history(),
        files: extras::seed_files(),
        reminders: extras::seed_reminders(),
        drafts: channels::seed_drafts(),
        threads,
        flagged_posts,
        custom_emojis: channels::seed_custom_emojis(),
        conferences: BTreeMap::new(),
        next_seq: 0x0190_0000_0000_7000_8000_0000_0001_0000,
        clock_ms: BASE_TS_MS + 7_200_000,
    }
}

fn seed_users() -> BTreeMap<Uuid, UserRecord> {
    let mut alex_props = BTreeMap::new();
    alex_props.insert(
        "customStatus".to_owned(),
        Value::String(
            json!({ "emoji": "hammer_and_wrench", "text": "Shipping kerm v0.2" }).to_string(),
        ),
    );
    let list = [
        make_user(
            (USER_ALEX, 1001, "alex"),
            ("Alex", "Mercer", "Alex"),
            false,
            alex_props,
        ),
        make_user(
            (USER_ALICE, 1002, "alice"),
            ("Alice", "Laurent", "Alice"),
            false,
            BTreeMap::new(),
        ),
        make_user(
            (USER_BOB, 1003, "bob"),
            ("Bob", "Keller", "Bob"),
            false,
            BTreeMap::new(),
        ),
        make_user(
            (USER_CHARLIE, 1004, "charlie"),
            ("Charlie", "Nguyen", "Charlie"),
            false,
            BTreeMap::new(),
        ),
        make_user(
            (USER_DANA, 1005, "dana"),
            ("Dana", "Vogel", "Dana"),
            false,
            BTreeMap::new(),
        ),
        make_user(
            (USER_CI_BOT, 1006, "ci-bot"),
            ("CI", "Bot", "CI Bot"),
            true,
            BTreeMap::new(),
        ),
    ];
    list.into_iter().map(|u| (u.id, u)).collect()
}

fn make_user(
    ident: (Uuid, u64, &str),
    names: (&str, &str, &str),
    is_bot: bool,
    props: BTreeMap<String, Value>,
) -> UserRecord {
    let (id, user_id, username) = ident;
    let (first, last, nick) = names;
    UserRecord {
        id,
        user_id,
        username: username.to_owned(),
        email: format!("{username}@acme.example"),
        first_name: first.to_owned(),
        last_name: last.to_owned(),
        nickname: nick.to_owned(),
        locale: "en".to_owned(),
        is_bot,
        delete_at: 0,
        props,
    }
}

fn seed_statuses() -> BTreeMap<Uuid, StatusRecord> {
    let entries = [
        (USER_ALEX, PresenceState::Online),
        (USER_ALICE, PresenceState::Online),
        (USER_BOB, PresenceState::Online),
        (USER_CHARLIE, PresenceState::Away),
        (USER_DANA, PresenceState::Dnd),
        (USER_CI_BOT, PresenceState::Online),
    ];
    entries
        .into_iter()
        .map(|(user_id, status)| {
            (
                user_id,
                StatusRecord {
                    user_id,
                    status,
                    manual: true,
                    last_activity_at: BASE_TS_MS + 6_900_000,
                },
            )
        })
        .collect()
}
