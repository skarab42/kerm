//! Rich curated posts for `#general` and `#dev` (Markdown, tables, code blocks, threads, permalinks).

use std::collections::BTreeMap;

use serde_json::json;
use uuid::Uuid;

use super::{
    BASE_TS_MS, CH_DEV, CH_GENERAL, USER_ALEX, USER_ALICE, USER_BOB, USER_CHARLIE, USER_DANA,
    misc_posts,
};
use crate::store::{PostMetadataRecord, PostRecord, ReactionRecord};

pub(crate) const POST_GENERAL_WELCOME: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1001);
const POST_GENERAL_WELCOME_REV_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1101);
const POST_GENERAL_WELCOME_REV_2: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1102);
pub(crate) const POST_GENERAL_SAVED: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1002);
pub(crate) const POST_GENERAL_FOLLOWUP: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1003);
pub(crate) const POST_GENERAL_TABLE: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1004);
pub(crate) const POST_GENERAL_PERMALINK: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_1005);

pub(crate) const POST_DEV_CODE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2001);
pub(crate) const POST_DEV_THREAD_ROOT: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2002);
const POST_DEV_REPLY_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2003);
const POST_DEV_REPLY_2: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2004);
const POST_DEV_REPLY_3: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2005);
const POST_DEV_TOML: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_2006);

pub(crate) fn seed_posts() -> BTreeMap<Uuid, PostRecord> {
    let mut map = BTreeMap::new();
    let dev_code = build_dev_code_post();
    for post in build_general_posts(&dev_code) {
        map.insert(post.id, post);
    }
    for post in build_dev_posts(dev_code) {
        map.insert(post.id, post);
    }
    for post in misc_posts::build_ops_and_misc_posts() {
        map.insert(post.id, post);
    }
    for post in misc_posts::build_dm_posts() {
        map.insert(post.id, post);
    }
    map
}

fn build_general_posts(quoted_dev_post: &PostRecord) -> Vec<PostRecord> {
    let welcome = build_welcome_post();
    let mut saved = make_post(
        POST_GENERAL_SAVED,
        CH_GENERAL,
        USER_ALICE,
        BASE_TS_MS + 690_000,
        "Reminder: release checklist is pinned in `#ops` — please flag this post if you need quick access 📌",
    );
    saved.is_pinned = true;

    let followup = make_post(
        POST_GENERAL_FOLLOWUP,
        CH_GENERAL,
        USER_BOB,
        BASE_TS_MS + 1_200_000,
        "Benchmarks look solid! Here is the cross-platform build matrix from this morning:",
    );
    let table = make_post(
        POST_GENERAL_TABLE,
        CH_GENERAL,
        USER_BOB,
        BASE_TS_MS + 1_240_000,
        "| Target | Runtime | Binary Size | Cold Start | Status |\n\
         | --- | --- | ---: | ---: | :---: |\n\
         | `x86_64-unknown-linux-gnu` | Tokio + rustls | 6.4 MiB | 14 ms | ✅ |\n\
         | `aarch64-apple-darwin` | Tokio + rustls | 6.1 MiB | 11 ms | ✅ |\n\
         | `x86_64-pc-windows-msvc` | Tokio + rustls | 6.8 MiB | 16 ms | ✅ |",
    );
    let permalink = build_permalink_post(quoted_dev_post);
    vec![welcome, saved, followup, table, permalink]
}

fn build_welcome_post() -> PostRecord {
    let mut welcome = make_post(
        POST_GENERAL_WELCOME,
        CH_GENERAL,
        USER_ALICE,
        BASE_TS_MS + 600_000,
        "### 🚀 Welcome to Acme Engineering\n\n\
         Good morning team! Key highlights for the **v0.2 sprint**:\n\
         - Zero-latency viewport rendering in `kerm-chat`\n\
         - Named custom keymaps (`default`, `vim`, `vscode`)\n\
         - Full docs at https://github.com/skarab42/kerm",
    );
    welcome.edit_at = BASE_TS_MS + 660_000;
    welcome.update_at = BASE_TS_MS + 660_000;
    welcome.metadata.reactions = vec![
        make_reaction(
            USER_ALEX,
            POST_GENERAL_WELCOME,
            "rocket",
            BASE_TS_MS + 610_000,
        ),
        make_reaction(
            USER_BOB,
            POST_GENERAL_WELCOME,
            "rocket",
            BASE_TS_MS + 615_000,
        ),
        make_reaction(
            USER_DANA,
            POST_GENERAL_WELCOME,
            "white_check_mark",
            BASE_TS_MS + 620_000,
        ),
    ];
    welcome
}

fn build_permalink_post(quoted_dev_post: &PostRecord) -> PostRecord {
    let mut permalink = make_post(
        POST_GENERAL_PERMALINK,
        CH_GENERAL,
        USER_ALEX,
        BASE_TS_MS + 2_400_000,
        &format!(
            "Sharing the new zero-copy parser snippet from `#dev`:\n\
             https://acme.kchat.infomaniak.com/acme/pl/{POST_DEV_CODE}"
        ),
    );
    permalink.metadata.embeds.push(json!({
        "type": "permalink",
        "data": {
            "post_id": quoted_dev_post.id,
            "team_name": "acme",
            "channel_id": CH_DEV,
            "channel_display_name": "dev",
            "channel_type": "O",
            "post": quoted_dev_post,
        }
    }));
    permalink.metadata.reactions = vec![make_reaction(
        USER_ALICE,
        POST_GENERAL_PERMALINK,
        "eyes",
        BASE_TS_MS + 2_450_000,
    )];
    permalink
}

fn build_dev_code_post() -> PostRecord {
    make_post(
        POST_DEV_CODE,
        CH_DEV,
        USER_BOB,
        BASE_TS_MS + 1_800_000,
        "Switched our frame cache to binary-search `line_offsets` for O(log N) viewport slicing:\n\n\
         ```rust\n\
         pub fn visible_slice(offsets: &[usize], scroll: usize) -> usize {\n\
             offsets.partition_point(|&line| line <= scroll).saturating_sub(1)\n\
         }\n\
         ```",
    )
}

fn build_dev_posts(dev_code: PostRecord) -> Vec<PostRecord> {
    let mut posts = vec![dev_code];
    posts.extend(build_dev_thread_posts());
    posts.push(make_post(
        POST_DEV_TOML,
        CH_DEV,
        USER_CHARLIE,
        BASE_TS_MS + 4_200_000,
        "Here is the clean `config.toml` snippet for Vim keymaps + Charm theme:\n\n\
         ```toml\n\
         [ui]\n\
         theme = \"charm\"\n\
         lang = \"en\"\n\n\
         [tui]\n\
         keymap = \"vim\"\n\
         mouse = true\n\
         ```",
    ));
    posts
}

fn build_dev_thread_posts() -> Vec<PostRecord> {
    let mut root = make_post(
        POST_DEV_THREAD_ROOT,
        CH_DEV,
        USER_ALICE,
        BASE_TS_MS + 3_000_000,
        "Should we ship the `catppuccin` and `gruvbox` presets in the default theme bundle? 🎨",
    );
    root.reply_count = 3;
    root.last_reply_at = Some(BASE_TS_MS + 3_360_000);
    root.metadata.reactions = vec![
        make_reaction(
            USER_BOB,
            POST_DEV_THREAD_ROOT,
            "eyes",
            BASE_TS_MS + 3_030_000,
        ),
        make_reaction(
            USER_ALEX,
            POST_DEV_THREAD_ROOT,
            "white_check_mark",
            BASE_TS_MS + 3_050_000,
        ),
    ];

    vec![
        root,
        make_reply(
            POST_DEV_REPLY_1,
            USER_BOB,
            POST_DEV_THREAD_ROOT,
            BASE_TS_MS + 3_120_000,
            "Yes! Both have great contrast in dark terminals and map cleanly to semantic roles.",
        ),
        make_reply(
            POST_DEV_REPLY_2,
            USER_ALEX,
            POST_DEV_THREAD_ROOT,
            BASE_TS_MS + 3_240_000,
            "Agreed — and `/theme new` lets users scaffold overrides in `<config_dir>/kerm/themes/`.",
        ),
        make_reply(
            POST_DEV_REPLY_3,
            USER_DANA,
            POST_DEV_THREAD_ROOT,
            BASE_TS_MS + 3_360_000,
            "I verified ANSI fallback colors for `NO_COLOR=1` as well. Ready to merge! ✨",
        ),
    ]
}

pub(super) fn make_post(
    id: Uuid,
    channel_id: Uuid,
    user_id: Uuid,
    create_at: u64,
    message: &str,
) -> PostRecord {
    PostRecord {
        id,
        channel_id,
        user_id,
        root_id: String::new(),
        original_id: String::new(),
        message: message.to_owned(),
        kind: String::new(),
        create_at,
        update_at: create_at,
        edit_at: 0,
        delete_at: 0,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        metadata: PostMetadataRecord::default(),
    }
}

fn make_reply(id: Uuid, user_id: Uuid, root_id: Uuid, create_at: u64, message: &str) -> PostRecord {
    let mut post = make_post(id, CH_DEV, user_id, create_at, message);
    post.root_id = root_id.to_string();
    post
}

fn make_reaction(user_id: Uuid, post_id: Uuid, emoji_name: &str, create_at: u64) -> ReactionRecord {
    ReactionRecord {
        user_id,
        post_id,
        emoji_name: emoji_name.to_owned(),
        create_at,
    }
}

pub(crate) fn seed_post_edit_history() -> BTreeMap<Uuid, Vec<PostRecord>> {
    let mut rev1 = make_post(
        POST_GENERAL_WELCOME_REV_1,
        CH_GENERAL,
        USER_ALICE,
        BASE_TS_MS + 600_000,
        "### 🚀 Welcome to Acme Engineering\n\n\
         Good morning team! Key highlights for the **v0.2 sprint**:\n\
         - Zero-latency viewport rendering in `kerm-chat`",
    );
    rev1.original_id = POST_GENERAL_WELCOME.to_string();

    let mut rev2 = make_post(
        POST_GENERAL_WELCOME_REV_2,
        CH_GENERAL,
        USER_ALICE,
        BASE_TS_MS + 600_000,
        "### 🚀 Welcome to Acme Engineering\n\n\
         Good morning team! Key highlights for the **v0.2 sprint**:\n\
         - Zero-latency viewport rendering in `kerm-chat`\n\
         - Named custom keymaps (`default`, `vim`, `vscode`)",
    );
    rev2.original_id = POST_GENERAL_WELCOME.to_string();
    rev2.edit_at = BASE_TS_MS + 630_000;
    rev2.update_at = BASE_TS_MS + 630_000;

    BTreeMap::from([(POST_GENERAL_WELCOME, vec![rev1, rev2])])
}
