//! Deterministic channels, memberships, categories, drafts, and threads seeding.

use std::collections::BTreeMap;

use serde_json::Value;
use uuid::Uuid;

use super::{
    BASE_TS_MS, CH_DESIGN, CH_DEV, CH_DM_ALICE, CH_DM_BOB, CH_DM_CHARLIE, CH_GENERAL, CH_OPS,
    CH_RANDOM, TEAM_ID, USER_ALEX, USER_ALICE, USER_BOB, USER_CHARLIE, posts::POST_DEV_THREAD_ROOT,
};
use crate::store::{
    CategoryRecord, ChannelRecord, CustomEmojiRecord, DraftRecord, MemberRecord, PostRecord,
    ThreadState, canonical_dm_name,
};

const DRAFT_RANDOM_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0901);

struct ChannelSpec<'a> {
    id: Uuid,
    team_id: Option<Uuid>,
    kind: &'a str,
    display: &'a str,
    name: String,
    header: &'a str,
    unread_roots: u64,
    mentions: u64,
    muted: bool,
}

struct ChannelStats {
    total: u64,
    roots: u64,
    last_post_at: u64,
    last_root_at: u64,
}

pub(super) fn seed_channels_and_members(
    posts: &BTreeMap<Uuid, PostRecord>,
) -> (BTreeMap<Uuid, ChannelRecord>, BTreeMap<Uuid, MemberRecord>) {
    let mut channels = BTreeMap::new();
    let mut members = BTreeMap::new();
    for spec in channel_specs().into_iter().chain(dm_specs()) {
        let stats = channel_post_stats(posts, spec.id);
        let (channel, member) = build_channel_pair(&spec, &stats);
        channels.insert(spec.id, channel);
        members.insert(spec.id, member);
    }
    (channels, members)
}

fn channel_specs() -> Vec<ChannelSpec<'static>> {
    vec![
        team_channel_spec(
            CH_GENERAL,
            "O",
            "general",
            "Company-wide announcements & release notes",
            (0, 0, false),
        ),
        team_channel_spec(
            CH_DEV,
            "O",
            "dev",
            "Rust workspace engineering, benchmarks & RFCs",
            (2, 0, false),
        ),
        team_channel_spec(
            CH_OPS,
            "P",
            "ops",
            "Production alerts, CI pipelines & deployments",
            (1, 1, false),
        ),
        team_channel_spec(
            CH_RANDOM,
            "O",
            "random",
            "Coffee breaks, dotfiles & keyboard builds",
            (0, 0, false),
        ),
        team_channel_spec(
            CH_DESIGN,
            "O",
            "design",
            "Brand tokens, color palettes & TUI ergonomics",
            (0, 0, true),
        ),
    ]
}

fn team_channel_spec(
    id: Uuid,
    kind: &'static str,
    name: &'static str,
    header: &'static str,
    flags: (u64, u64, bool),
) -> ChannelSpec<'static> {
    let (unread_roots, mentions, muted) = flags;
    ChannelSpec {
        id,
        team_id: Some(TEAM_ID),
        kind,
        display: name,
        name: name.to_owned(),
        header,
        unread_roots,
        mentions,
        muted,
    }
}

fn dm_specs() -> Vec<ChannelSpec<'static>> {
    [
        (CH_DM_ALICE, USER_ALICE),
        (CH_DM_BOB, USER_BOB),
        (CH_DM_CHARLIE, USER_CHARLIE),
    ]
    .into_iter()
    .map(|(id, peer)| ChannelSpec {
        id,
        team_id: None,
        kind: "D",
        display: "",
        name: canonical_dm_name(USER_ALEX, peer),
        header: "",
        unread_roots: 0,
        mentions: 0,
        muted: false,
    })
    .collect()
}

fn build_channel_pair(
    spec: &ChannelSpec<'_>,
    stats: &ChannelStats,
) -> (ChannelRecord, MemberRecord) {
    let channel = ChannelRecord {
        id: spec.id,
        team_id: spec.team_id,
        kind: spec.kind.to_owned(),
        display_name: spec.display.to_owned(),
        name: spec.name.clone(),
        header: spec.header.to_owned(),
        purpose: spec.header.to_owned(),
        last_post_at: stats.last_post_at,
        last_root_post_at: stats.last_root_at,
        total_msg_count: stats.total,
        total_msg_count_root: stats.roots,
        creator_id: USER_ALEX,
        delete_at: 0,
    };
    let mut notify_props = BTreeMap::new();
    if spec.muted {
        notify_props.insert(
            "mark_unread".to_owned(),
            Value::String("mention".to_owned()),
        );
    }
    let member = MemberRecord {
        channel_id: spec.id,
        user_id: USER_ALEX,
        last_viewed_at: stats
            .last_post_at
            .saturating_sub(spec.unread_roots * 60_000),
        msg_count: stats.total.saturating_sub(spec.unread_roots),
        mention_count: spec.mentions,
        msg_count_root: stats.roots.saturating_sub(spec.unread_roots),
        mention_count_root: spec.mentions,
        urgent_mention_count: 0,
        notify_props,
    };
    (channel, member)
}

fn channel_post_stats(posts: &BTreeMap<Uuid, PostRecord>, channel_id: Uuid) -> ChannelStats {
    let mut stats = ChannelStats {
        total: 0,
        roots: 0,
        last_post_at: BASE_TS_MS,
        last_root_at: BASE_TS_MS,
    };
    for post in posts.values().filter(|p| p.channel_id == channel_id) {
        stats.total += 1;
        stats.last_post_at = stats.last_post_at.max(post.create_at);
        if post.root_id.is_empty() {
            stats.roots += 1;
            stats.last_root_at = stats.last_root_at.max(post.create_at);
        }
    }
    stats
}

pub(super) fn seed_categories() -> (Vec<CategoryRecord>, Vec<String>) {
    let categories = vec![
        make_category("cat_favorites", "favorites", "Favorites", vec![CH_GENERAL]),
        make_category(
            "cat_engineering",
            "custom",
            "Engineering",
            vec![CH_DEV, CH_OPS],
        ),
        make_category(
            "cat_channels",
            "channels",
            "Channels",
            vec![CH_RANDOM, CH_DESIGN],
        ),
        make_category(
            "cat_direct_messages",
            "direct_messages",
            "Direct Messages",
            vec![CH_DM_ALICE, CH_DM_BOB, CH_DM_CHARLIE],
        ),
    ];
    let order = categories.iter().map(|c| c.id.clone()).collect();
    (categories, order)
}

fn make_category(
    id: &str,
    kind: &str,
    display_name: &str,
    channel_ids: Vec<Uuid>,
) -> CategoryRecord {
    CategoryRecord {
        id: id.to_owned(),
        user_id: USER_ALEX,
        team_id: TEAM_ID,
        kind: kind.to_owned(),
        display_name: display_name.to_owned(),
        channel_ids,
        muted: false,
        collapsed: false,
    }
}

pub(super) fn seed_drafts() -> Vec<DraftRecord> {
    vec![DraftRecord {
        id: DRAFT_RANDOM_ID,
        user_id: USER_ALEX,
        channel_id: CH_RANDOM,
        root_id: String::new(),
        message: "Anyone up for specialty coffee after the sprint retro? ☕".to_owned(),
        create_at: BASE_TS_MS + 6_800_000,
        update_at: BASE_TS_MS + 6_800_000,
        delete_at: 0,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority: None,
    }]
}

pub(super) fn seed_threads(posts: &BTreeMap<Uuid, PostRecord>) -> BTreeMap<Uuid, ThreadState> {
    let mut threads = BTreeMap::new();
    let last_viewed = posts
        .get(&POST_DEV_THREAD_ROOT)
        .map_or(BASE_TS_MS, |p| p.create_at + 180_000);
    threads.insert(
        POST_DEV_THREAD_ROOT,
        ThreadState {
            following: true,
            last_viewed_at: last_viewed,
            unread_replies: 1,
            unread_mentions: 0,
        },
    );
    threads
}

pub(super) fn seed_custom_emojis() -> Vec<CustomEmojiRecord> {
    vec![
        CustomEmojiRecord {
            id: "emoji-shipit".to_owned(),
            name: "shipit".to_owned(),
        },
        CustomEmojiRecord {
            id: "emoji-kerm".to_owned(),
            name: "kerm".to_owned(),
        },
    ]
}
