//! Deterministic seed fixtures for channel rosters, groups, pending guests, files,
//! unjoined/archived browse channels, and message reminders.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::{
    BASE_TS_MS, CH_DESIGN, CH_DEV, CH_DM_ALICE, CH_DM_BOB, CH_DM_CHARLIE, CH_GENERAL, CH_OPS,
    CH_RANDOM, TEAM_ID, USER_ALEX, USER_ALICE, USER_BOB, USER_CHARLIE, USER_CI_BOT, USER_DANA,
    posts::{POST_DEV_CODE, POST_DEV_THREAD_ROOT, POST_GENERAL_SAVED, POST_GENERAL_TABLE},
};
use crate::store::{
    ChannelGroupRecord, ChannelRecord, ChannelRosterEntry, FileInfoRecord, PendingGuestRecord,
    ReminderRecord,
};

pub(crate) const CH_ANNOUNCEMENTS: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0206);
pub(crate) const CH_RUST_RFC: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0207);
pub(crate) const CH_LEGACY_ARCHIVED: Uuid =
    Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0208);

const REMINDER_1_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0801);
const REMINDER_2_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0802);

pub(super) fn seed_unjoined_and_archived_channels(channels: &mut BTreeMap<Uuid, ChannelRecord>) {
    let extra = [
        ChannelRecord {
            id: CH_ANNOUNCEMENTS,
            team_id: Some(TEAM_ID),
            kind: "O".to_owned(),
            display_name: "announcements".to_owned(),
            name: "announcements".to_owned(),
            header: "Product launches & company milestones".to_owned(),
            purpose: "Product launches & company milestones".to_owned(),
            last_post_at: BASE_TS_MS + 5_000_000,
            last_root_post_at: BASE_TS_MS + 5_000_000,
            total_msg_count: 12,
            total_msg_count_root: 8,
            creator_id: USER_ALICE,
            delete_at: 0,
        },
        ChannelRecord {
            id: CH_RUST_RFC,
            team_id: Some(TEAM_ID),
            kind: "O".to_owned(),
            display_name: "rust-rfc".to_owned(),
            name: "rust-rfc".to_owned(),
            header: "Architecture proposals, ADRs & crate reviews".to_owned(),
            purpose: "Architecture proposals, ADRs & crate reviews".to_owned(),
            last_post_at: BASE_TS_MS + 4_500_000,
            last_root_post_at: BASE_TS_MS + 4_500_000,
            total_msg_count: 7,
            total_msg_count_root: 4,
            creator_id: USER_BOB,
            delete_at: 0,
        },
        ChannelRecord {
            id: CH_LEGACY_ARCHIVED,
            team_id: Some(TEAM_ID),
            kind: "O".to_owned(),
            display_name: "legacy-v1".to_owned(),
            name: "legacy-v1".to_owned(),
            header: "Archived v1 migration channel".to_owned(),
            purpose: "Archived v1 migration channel".to_owned(),
            last_post_at: BASE_TS_MS,
            last_root_post_at: BASE_TS_MS,
            total_msg_count: 3,
            total_msg_count_root: 3,
            creator_id: USER_ALEX,
            delete_at: BASE_TS_MS + 100_000,
        },
    ];
    for ch in extra {
        channels.insert(ch.id, ch);
    }
}

pub(super) fn seed_channel_rosters() -> BTreeMap<Uuid, Vec<ChannelRosterEntry>> {
    let full: &[(Uuid, bool)] = &[
        (USER_ALEX, true),
        (USER_ALICE, true),
        (USER_BOB, false),
        (USER_CHARLIE, false),
        (USER_DANA, false),
        (USER_CI_BOT, false),
    ];
    let dev: &[(Uuid, bool)] = &[
        (USER_ALEX, true),
        (USER_ALICE, false),
        (USER_BOB, true),
        (USER_CHARLIE, false),
        (USER_DANA, false),
    ];
    let ops: &[(Uuid, bool)] = &[(USER_ALEX, true), (USER_BOB, false), (USER_CI_BOT, false)];
    let design: &[(Uuid, bool)] = &[(USER_ALEX, false), (USER_ALICE, true), (USER_DANA, false)];
    let extra: &[(Uuid, bool)] = &[(USER_ALICE, true), (USER_BOB, false)];

    let mut map = BTreeMap::new();
    for (ch_id, roster) in [
        (CH_GENERAL, full),
        (CH_RANDOM, full),
        (CH_DEV, dev),
        (CH_OPS, ops),
        (CH_DESIGN, design),
        (CH_ANNOUNCEMENTS, extra),
        (CH_RUST_RFC, extra),
        (CH_LEGACY_ARCHIVED, extra),
    ] {
        map.insert(ch_id, make_roster(ch_id, roster));
    }
    for (dm_id, peer) in [
        (CH_DM_ALICE, USER_ALICE),
        (CH_DM_BOB, USER_BOB),
        (CH_DM_CHARLIE, USER_CHARLIE),
    ] {
        map.insert(
            dm_id,
            make_roster(dm_id, &[(USER_ALEX, false), (peer, false)]),
        );
    }
    map
}

fn make_roster(channel_id: Uuid, members: &[(Uuid, bool)]) -> Vec<ChannelRosterEntry> {
    members
        .iter()
        .map(|&(user_id, is_admin)| ChannelRosterEntry {
            channel_id,
            user_id,
            roles: if is_admin {
                "channel_user channel_admin".to_owned()
            } else {
                "channel_user".to_owned()
            },
            scheme_user: true,
            scheme_admin: is_admin,
            scheme_guest: false,
            notify_props: BTreeMap::new(),
        })
        .collect()
}

pub(super) fn seed_channel_groups() -> BTreeMap<Uuid, Vec<ChannelGroupRecord>> {
    let platform = ChannelGroupRecord {
        id: "grp-platform".to_owned(),
        name: "platform".to_owned(),
        display_name: "Platform Team".to_owned(),
        description: "Core Rust & infrastructure engineers".to_owned(),
        member_count: 5,
        allow_reference: true,
    };
    let mut map = BTreeMap::new();
    map.insert(CH_GENERAL, vec![platform.clone()]);
    map.insert(CH_DEV, vec![platform]);
    map
}

pub(super) fn seed_pending_guests() -> Vec<PendingGuestRecord> {
    vec![PendingGuestRecord {
        id: "inv-guest-01".to_owned(),
        email: "contractor@partner.example".to_owned(),
        first_name: "Sam".to_owned(),
        last_name: "Rivera".to_owned(),
        created_at: "2026-04-01T10:00:00Z".to_owned(),
        create_at: BASE_TS_MS + 500_000,
        channels: vec![CH_GENERAL],
    }]
}

pub(super) fn seed_files() -> Vec<FileInfoRecord> {
    vec![
        FileInfoRecord {
            id: "file-arch-pdf".to_owned(),
            name: "architecture-v2.pdf".to_owned(),
            extension: "pdf".to_owned(),
            size: 482_304,
            mime_type: "application/pdf".to_owned(),
            post_id: POST_GENERAL_SAVED,
            channel_id: CH_GENERAL,
            user_id: USER_ALICE,
            create_at: BASE_TS_MS + 690_000,
        },
        FileInfoRecord {
            id: "file-matrix-png".to_owned(),
            name: "release-matrix.png".to_owned(),
            extension: "png".to_owned(),
            size: 194_560,
            mime_type: "image/png".to_owned(),
            post_id: POST_GENERAL_TABLE,
            channel_id: CH_GENERAL,
            user_id: USER_BOB,
            create_at: BASE_TS_MS + 1_240_000,
        },
        FileInfoRecord {
            id: "file-bench-csv".to_owned(),
            name: "benchmarks.csv".to_owned(),
            extension: "csv".to_owned(),
            size: 28_672,
            mime_type: "text/csv".to_owned(),
            post_id: POST_DEV_CODE,
            channel_id: CH_DEV,
            user_id: USER_BOB,
            create_at: BASE_TS_MS + 1_800_000,
        },
        FileInfoRecord {
            id: "file-demo-mp4".to_owned(),
            name: "sprint-demo.mp4".to_owned(),
            extension: "mp4".to_owned(),
            size: 4_718_592,
            mime_type: "video/mp4".to_owned(),
            post_id: POST_DEV_THREAD_ROOT,
            channel_id: CH_DEV,
            user_id: USER_ALICE,
            create_at: BASE_TS_MS + 3_000_000,
        },
    ]
}

pub(super) fn seed_reminders() -> Vec<ReminderRecord> {
    vec![
        ReminderRecord {
            id: REMINDER_1_ID,
            post_id: POST_GENERAL_SAVED,
            team_user_id: USER_ALEX,
            planned_at: "2027-01-15T09:00:00Z".to_owned(),
        },
        ReminderRecord {
            id: REMINDER_2_ID,
            post_id: POST_DEV_THREAD_ROOT,
            team_user_id: USER_ALEX,
            planned_at: "2027-01-16T14:30:00Z".to_owned(),
        },
    ]
}
