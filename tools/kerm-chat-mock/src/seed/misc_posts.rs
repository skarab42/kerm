//! Curated posts for `#ops`, `#random`, `#design`, and direct messages.

use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    BASE_TS_MS, CH_DESIGN, CH_DM_ALICE, CH_DM_BOB, CH_DM_CHARLIE, CH_OPS, CH_RANDOM, USER_ALEX,
    USER_ALICE, USER_BOB, USER_CHARLIE, USER_CI_BOT, USER_DANA, posts::make_post,
};
use crate::store::PostRecord;

const POST_OPS_WEBHOOK: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_3001);
const POST_OPS_MENTION: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_3002);
const POST_RANDOM_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_4001);
const POST_DESIGN_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_5001);
const POST_DM_ALICE_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_6001);
const POST_DM_ALICE_2: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_6002);
const POST_DM_BOB_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_6003);
const POST_DM_CHARLIE_1: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_6004);

pub(super) fn build_ops_and_misc_posts() -> Vec<PostRecord> {
    vec![
        build_ops_webhook_post(),
        make_post(
            POST_OPS_MENTION,
            CH_OPS,
            USER_DANA,
            BASE_TS_MS + 5_400_000,
            "@alex staging cluster is green — ready to cut the `v0.2.0` tag whenever you are! 🚢",
        ),
        make_post(
            POST_RANDOM_1,
            CH_RANDOM,
            USER_CHARLIE,
            BASE_TS_MS + 2_100_000,
            "Just dialed in a new Ethiopian pour-over in the kitchen ☕",
        ),
        make_post(
            POST_DESIGN_1,
            CH_DESIGN,
            USER_DANA,
            BASE_TS_MS + 2_800_000,
            "Updated the 7x7 dot-matrix brand icons for high-DPI terminals.",
        ),
    ]
}

fn build_ops_webhook_post() -> PostRecord {
    let mut webhook = make_post(
        POST_OPS_WEBHOOK,
        CH_OPS,
        USER_CI_BOT,
        BASE_TS_MS + 5_000_000,
        "",
    );
    webhook
        .props
        .insert("from_webhook".to_owned(), Value::String("true".to_owned()));
    webhook.props.insert(
        "override_username".to_owned(),
        Value::String("GitHub CI".to_owned()),
    );
    webhook.props.insert(
        "attachments".to_owned(),
        json!([{
            "fallback": "CI Pipeline #418 passed on main",
            "color": "#2eb886",
            "pretext": "Release verification pipeline completed",
            "author_name": "github-actions",
            "title": "Build #418 — main (all gates green)",
            "title_link": "https://github.com/skarab42/kerm/actions",
            "text": "fmt, clippy, rustdoc, workspace tests, and cargo-deny passed on Linux, macOS, and Windows.",
            "fields": [
                { "title": "Branch", "value": "main", "short": true },
                { "title": "Duration", "value": "2m 14s", "short": true },
                { "title": "Tests", "value": "742 passed / 0 failed", "short": true },
                { "title": "Advisories", "value": "0 vulnerabilities", "short": true }
            ],
            "footer": "Acme CI • kerm workspace"
        }]),
    );
    webhook
}

pub(super) fn build_dm_posts() -> Vec<PostRecord> {
    vec![
        make_post(
            POST_DM_ALICE_1,
            CH_DM_ALICE,
            USER_ALICE,
            BASE_TS_MS + 4_500_000,
            "Hey Alex! Can you review the visual docs demo script before noon?",
        ),
        make_post(
            POST_DM_ALICE_2,
            CH_DM_ALICE,
            USER_ALEX,
            BASE_TS_MS + 4_560_000,
            "On it! Running the local deterministic demo server right now 👍",
        ),
        make_post(
            POST_DM_BOB_1,
            CH_DM_BOB,
            USER_BOB,
            BASE_TS_MS + 4_800_000,
            "Thanks for the `cargo-deny` review — clean sweep across all targets.",
        ),
        make_post(
            POST_DM_CHARLIE_1,
            CH_DM_CHARLIE,
            USER_CHARLIE,
            BASE_TS_MS + 4_900_000,
            "Stepping away for lunch, back at 13:30!",
        ),
    ]
}
