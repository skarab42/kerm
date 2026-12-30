use std::collections::HashSet;

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory, ChannelType};
use uuid::Uuid;

use super::*;
use crate::sidebar::{SECTION_CHANNELS, SECTION_FAVORITES, custom_section_id};

fn uid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn make_cat(
    id: &str,
    kind: &str,
    name: &str,
    sorting: CategorySorting,
    channel_ids: Vec<Uuid>,
) -> ChannelCategory {
    ChannelCategory {
        id: id.to_owned(),
        user_id: None,
        team_id: None,
        kind: kind.to_owned(),
        display_name: name.to_owned(),
        channel_ids,
        muted: false,
        collapsed: false,
        sorting,
    }
}

fn vis(ids: &[Uuid]) -> HashSet<Uuid> {
    ids.iter().copied().collect()
}

fn vis_all(channels: &HashSet<Uuid>) -> SidebarMoveVisibility<'_> {
    SidebarMoveVisibility {
        channels,
        categories: None,
    }
}

fn standard_workspace(
    ch_a: Uuid,
    ch_b: Uuid,
    ch_c: Uuid,
    dm_1: Uuid,
) -> (Vec<ChannelCategory>, Vec<String>) {
    let cats = vec![
        make_cat(
            "fav",
            "favorites",
            "Favorites",
            CategorySorting::Default,
            vec![],
        ),
        make_cat(
            "dm",
            "direct_messages",
            "Direct Messages",
            CategorySorting::Default,
            vec![dm_1],
        ),
        make_cat(
            "ops",
            "custom",
            "Ops",
            CategorySorting::Default,
            vec![ch_a, ch_b],
        ),
        make_cat(
            "ch",
            "channels",
            "Channels",
            CategorySorting::Default,
            vec![ch_c],
        ),
    ];
    let order = vec![
        "fav".to_owned(),
        "dm".to_owned(),
        "ops".to_owned(),
        "ch".to_owned(),
    ];
    (cats, order)
}

#[test]
fn start_category_checks_eligibility_and_normalizes_order() {
    let fav = make_cat("fav", "favorites", "Fav", CategorySorting::Default, vec![]);
    let ch = make_cat("ch", "channels", "Ch", CategorySorting::Default, vec![]);
    let weird = make_cat("weird", "unknown", "W", CategorySorting::Default, vec![]);

    assert_eq!(
        SidebarMoveSession::start_category("ch", std::slice::from_ref(&ch), &[], None),
        None
    );
    let cats = vec![fav, ch, weird];
    for id in ["weird", "missing"] {
        assert_eq!(
            SidebarMoveSession::start_category(id, &cats, &[], None),
            None
        );
    }

    // Stale IDs in category_order are normalized away on start.
    let stale_order = vec!["stale".to_owned(), "ch".to_owned()];
    let session = SidebarMoveSession::start_category("fav", &cats, &stale_order, None);
    assert!(session.is_some());
    if let Some(session) = session {
        assert_eq!(
            session.target(),
            &SidebarMoveTarget::Category {
                category_id: "fav".to_owned(),
            }
        );
        // Unchanged normalized order produces None on commit.
        assert_eq!(session.commit(&cats, &stale_order, uid(1), uid(2)), None);
    }
}

#[test]
fn category_step_commit_and_cancel_lifecycle() {
    let (mut cats, mut order) = standard_workspace(uid(10), uid(11), uid(12), uid(20));
    let empty_vis = HashSet::new();

    let session = SidebarMoveSession::start_category("ops", &cats, &order, None);
    assert!(session.is_some());
    if let Some(session) = session {
        assert!(!session.step(0, &mut cats, &mut order, vis_all(&empty_vis)));
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&empty_vis)));
        assert_eq!(order, vec!["fav", "ops", "dm", "ch"]);
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&empty_vis)));
        assert_eq!(order, vec!["ops", "fav", "dm", "ch"]);
        // Already at top bound.
        assert!(!session.step(-1, &mut cats, &mut order, vis_all(&empty_vis)));

        // Commit produces new order + original rollback_order.
        let commit = session.commit(&cats, &order, uid(1), uid(2));
        assert_eq!(
            commit,
            Some(SidebarMoveCommit::CategoryOrder {
                order: vec![
                    "ops".to_owned(),
                    "fav".to_owned(),
                    "dm".to_owned(),
                    "ch".to_owned(),
                ],
                rollback_order: vec![
                    "fav".to_owned(),
                    "dm".to_owned(),
                    "ops".to_owned(),
                    "ch".to_owned(),
                ],
            })
        );
    }

    // Cancel restores exact original order.
    let before_cancel = order.clone();
    let session2 = SidebarMoveSession::start_category("ops", &cats, &order, None);
    assert!(session2.is_some());
    if let Some(session2) = session2 {
        assert!(session2.step(1, &mut cats, &mut order, vis_all(&empty_vis)));
        assert_ne!(order, before_cancel);
        session2.cancel(&mut cats, &mut order);
        assert_eq!(order, before_cancel);
    }
}

#[test]
fn category_step_skips_hidden_empty_standard_categories() {
    let (mut cats, mut order) = standard_workspace(uid(10), uid(11), uid(12), uid(20));
    let empty_vis = HashSet::new();
    // Suppose `fav` and `ops` are hidden, leaving only `dm` and `ch` visible?
    // Or `fav` (idx 0) and `ch` (idx 3) hidden, leaving `dm` (idx 1) and `ops` (idx 2):
    // Better: order = [fav(hidden), dm(visible), ops(hidden), ch(visible)]
    let vis_cats: HashSet<String> = ["dm".to_owned(), "ch".to_owned()].into_iter().collect();
    let visibility = SidebarMoveVisibility {
        channels: &empty_vis,
        categories: Some(&vis_cats),
    };

    // Single visible category is ineligible.
    let single_vis: HashSet<String> = HashSet::from(["dm".to_owned()]);
    assert_eq!(
        SidebarMoveSession::start_category("dm", &cats, &order, Some(&single_vis)),
        None
    );

    let session = SidebarMoveSession::start_category("dm", &cats, &order, Some(&vis_cats));
    assert!(session.is_some());
    if let Some(session) = session {
        // Stepping up from `dm` cannot swap with hidden `fav`.
        assert!(!session.step(-1, &mut cats, &mut order, visibility));
        // Stepping down skips hidden `ops` and lands directly after visible `ch`.
        assert!(session.step(1, &mut cats, &mut order, visibility));
        assert_eq!(order, vec!["fav", "ops", "ch", "dm"]);
        // Already at bottom of visible categories.
        assert!(!session.step(1, &mut cats, &mut order, visibility));
        // Stepping back up skips directly before visible `ch`.
        assert!(session.step(-1, &mut cats, &mut order, visibility));
        assert_eq!(order, vec!["fav", "ops", "dm", "ch"]);
    }
}

#[test]
fn start_channel_rejects_virtual_sections_and_ineligible_single_categories() {
    let (a, b, stale) = (uid(10), uid(11), uid(99));
    let (cats, _) = standard_workspace(a, b, uid(12), uid(20));
    let visible = vis(&[a, b, uid(12), uid(20)]);

    for virtual_sec in [SECTION_UNREADS, SECTION_MUTED] {
        assert_eq!(
            SidebarMoveSession::start_channel(a, ChannelType::Public, virtual_sec, &cats, &visible),
            None
        );
    }

    // Single Alphabetical category with only an incompatible DM category -> not eligible.
    let single_alpha = vec![
        make_cat("ch", "channels", "Ch", CategorySorting::Default, vec![a, b]),
        make_cat(
            "dm",
            "direct_messages",
            "DM",
            CategorySorting::Default,
            vec![],
        ),
    ];
    assert_eq!(
        SidebarMoveSession::start_channel(
            a,
            ChannelType::Public,
            SECTION_CHANNELS,
            &single_alpha,
            &vis(&[a, b]),
        ),
        None
    );

    // Single Manual category with only a stale sibling -> not eligible.
    let single_stale = vec![make_cat(
        "fav",
        "favorites",
        "Fav",
        CategorySorting::Manual,
        vec![a, stale],
    )];
    assert_eq!(
        SidebarMoveSession::start_channel(
            a,
            ChannelType::Public,
            SECTION_FAVORITES,
            &single_stale,
            &vis(&[a]),
        ),
        None
    );
}

#[test]
fn start_channel_accepts_manual_category_with_two_visible_channels() {
    let (a, b) = (uid(10), uid(11));
    let single_manual = vec![make_cat(
        "fav",
        "favorites",
        "Fav",
        CategorySorting::Manual,
        vec![a, b],
    )];
    assert!(
        SidebarMoveSession::start_channel(
            a,
            ChannelType::Public,
            SECTION_FAVORITES,
            &single_manual,
            &vis(&[a, b]),
        )
        .is_some()
    );
}

#[test]
fn channel_manual_intra_category_reorder_skips_invisible_uuids_and_commits_single_request() {
    let (a, h1, b, h2, c) = (uid(1), uid(2), uid(3), uid(4), uid(5));
    let mut ops = make_cat(
        "ops",
        "custom",
        "Ops",
        CategorySorting::Manual,
        vec![a, h1, b, h2, c],
    );
    ops.muted = true;
    ops.collapsed = false;
    let mut cats = vec![ops];
    let mut order = vec!["ops".to_owned()];
    let visible = vis(&[a, b, c]);

    let session = SidebarMoveSession::start_channel(
        c,
        ChannelType::Public,
        &custom_section_id("ops"),
        &cats,
        &visible,
    );
    assert!(session.is_some());
    if let Some(session) = session {
        // Move C up past hidden h2 to immediately precede visible B.
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![a, h1, c, b, h2]);

        // Move C up again past hidden h1 to immediately precede visible A.
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![c, a, h1, b, h2]);

        // At top with no other compatible category -> no-op.
        assert!(!session.step(-1, &mut cats, &mut order, vis_all(&visible)));

        // Move C down once to immediately follow visible A.
        assert!(session.step(1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![a, c, h1, b, h2]);

        // Commit produces exactly 1 UpdateChannelCategoryRequest preserving metadata.
        let commit = session.commit(&cats, &order, uid(100), uid(200));
        assert!(matches!(commit, Some(SidebarMoveCommit::Categories { .. })));
        if let Some(SidebarMoveCommit::Categories { requests, .. }) = commit {
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].id, "ops");
            assert_eq!(requests[0].channel_ids, vec![a, c, h1, b, h2]);
            assert_eq!(requests[0].sorting, CategorySorting::Manual);
            assert!(requests[0].muted);
        }
    }
}

#[test]
fn channel_boundary_crossing_skips_incompatible_categories_and_uses_correct_insertion_edge() {
    let (a, b, c, dm1) = (uid(10), uid(11), uid(12), uid(20));
    let (mut cats, mut order) = standard_workspace(a, b, c, dm1);
    cats[0].channel_ids = vec![uid(30)]; // fav has [30]
    let visible = vis(&[a, b, c, dm1, uid(30)]);

    // Grab Public channel A at top of `ops` (Manual).
    let session = SidebarMoveSession::start_channel(
        a,
        ChannelType::Public,
        &custom_section_id("ops"),
        &cats,
        &visible,
    );
    assert!(session.is_some());
    if let Some(session) = session {
        // Step up crosses out of `ops`, skips `dm` (incompatible with Public), appends to `fav`.
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![uid(30), a]);
        assert_eq!(cats[1].channel_ids, vec![dm1]);
        assert_eq!(cats[2].channel_ids, vec![b]);

        // Step down crosses back out of `fav`, skips `dm`, prepends to `ops` at index 0.
        assert!(session.step(1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![uid(30)]);
        assert_eq!(cats[2].channel_ids, vec![a, b]);

        // Returned to exact original position -> commit returns None!
        assert_eq!(session.commit(&cats, &order, uid(1), uid(2)), None);
    }

    // Grab Direct channel `dm1` in `dm` (Recent): step down skips `ch`? No, `ops` is custom
    // (compatible), then `ch` is incompatible.
    let dm_session = SidebarMoveSession::start_channel(
        dm1,
        ChannelType::Direct,
        "direct_messages",
        &cats,
        &visible,
    );
    assert!(dm_session.is_some());
    if let Some(dm_session) = dm_session {
        assert!(dm_session.step(1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[1].channel_ids, Vec::<Uuid>::new());
        assert_eq!(cats[2].channel_ids, vec![dm1, a, b]);
        // Moving down past `ops` (after stepping past a and b) must NOT enter `ch`.
        assert!(dm_session.step(2, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[2].channel_ids, vec![a, b, dm1]);
        assert!(!dm_session.step(1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[3].channel_ids, vec![c]);

        // Cross-category commit returns 2 requests (`dm` and `ops`).
        let commit = dm_session.commit(&cats, &order, uid(1), uid(2));
        if let Some(SidebarMoveCommit::Categories { requests, .. }) = commit {
            let ids: Vec<&str> = requests.iter().map(|r| r.id.as_str()).collect();
            assert_eq!(ids, vec!["dm", "ops"]);
        } else {
            assert!(matches!(commit, Some(SidebarMoveCommit::Categories { .. })));
        }
    }
}

#[test]
fn channel_in_alphabetical_or_recent_category_jumps_without_mutating_sorting() {
    let (a, b, c1, c2, dm1) = (uid(10), uid(11), uid(12), uid(13), uid(20));
    let (mut cats, mut order) = standard_workspace(a, b, c1, dm1);
    cats[3].channel_ids = vec![c1, c2];
    let visible = vis(&[a, b, c1, c2, dm1]);

    // `ch` has Default sorting -> effective Alphabetical.
    // Stepping up jumps directly out of `ch` into `ops` without reordering `c1`/`c2` or mutating sorting.
    let session = SidebarMoveSession::start_channel(
        c2,
        ChannelType::Public,
        SECTION_CHANNELS,
        &cats,
        &visible,
    );
    assert!(session.is_some());
    if let Some(session) = session {
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[3].channel_ids, vec![c1]);
        assert_eq!(cats[3].sorting, CategorySorting::Default);
        assert_eq!(cats[2].channel_ids, vec![a, b, c2]);
        assert_eq!(cats[2].sorting, CategorySorting::Default);

        // Cancel restores exact pre-move categories snapshot.
        session.cancel(&mut cats, &mut order);
        assert_eq!(cats[3].channel_ids, vec![c1, c2]);
        assert_eq!(cats[2].channel_ids, vec![a, b]);
    }
}

#[test]
fn uncategorized_fallback_channel_steps_into_adjacent_compatible_category() {
    let (a, b, uncat_pub, dm1) = (uid(10), uid(11), uid(50), uid(20));
    let (mut cats, mut order) = standard_workspace(a, b, uid(12), dm1);
    let visible = vis(&[a, b, uid(12), uncat_pub, dm1]);

    // `uncat_pub` is not in any category's `channel_ids`; fallback is `ch` (Alphabetical).
    let session = SidebarMoveSession::start_channel(
        uncat_pub,
        ChannelType::Public,
        SECTION_CHANNELS,
        &cats,
        &visible,
    );
    assert!(session.is_some());
    if let Some(session) = session {
        // Stepping down from `ch` (last compatible category) is a no-op.
        assert!(!session.step(1, &mut cats, &mut order, vis_all(&visible)));
        // Stepping up jumps to `ops` at the end.
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[2].channel_ids, vec![a, b, uncat_pub]);

        let commit = session.commit(&cats, &order, uid(1), uid(2));
        if let Some(SidebarMoveCommit::Categories { requests, .. }) = commit {
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].id, "ops");
            assert_eq!(requests[0].channel_ids, vec![a, b, uncat_pub]);
        } else {
            assert!(matches!(commit, Some(SidebarMoveCommit::Categories { .. })));
        }
    }
}

#[test]
fn uncategorized_channel_in_manual_fallback_reorders_within_fallback_first() {
    let (a, uncat_pub) = (uid(10), uid(50));
    let mut cats = vec![make_cat(
        "ch",
        "channels",
        "Channels",
        CategorySorting::Manual,
        vec![a],
    )];
    let mut order = vec!["ch".to_owned()];
    let visible = vis(&[a, uncat_pub]);

    let session = SidebarMoveSession::start_channel(
        uncat_pub,
        ChannelType::Public,
        SECTION_CHANNELS,
        &cats,
        &visible,
    );
    assert!(session.is_some());
    if let Some(session) = session {
        assert!(session.step(-1, &mut cats, &mut order, vis_all(&visible)));
        assert_eq!(cats[0].channel_ids, vec![uncat_pub, a]);
    }
}

#[test]
fn can_move_helpers_match_eligibility_without_allocating_sessions() {
    let (a, b) = (uid(10), uid(11));
    let cats = vec![
        make_cat("fav", "favorites", "Fav", CategorySorting::Manual, vec![a]),
        make_cat("ch", "channels", "Ch", CategorySorting::Default, vec![b]),
        make_cat(
            "weird",
            "unknown",
            "Unknown",
            CategorySorting::Default,
            vec![],
        ),
    ];
    let vis_both = HashSet::from(["fav".to_owned(), "ch".to_owned()]);
    let vis_one = HashSet::from(["fav".to_owned()]);

    assert!(can_move_category("fav", &cats, None::<&HashSet<String>>));
    assert!(can_move_category("fav", &cats, Some(&vis_both)));
    assert!(!can_move_category("fav", &cats, Some(&vis_one)));
    assert!(!can_move_category("weird", &cats, None::<&HashSet<String>>));

    assert!(can_move_channel(
        a,
        ChannelType::Public,
        SECTION_FAVORITES,
        &cats,
        &vis(&[a, b]),
    ));
    assert!(!can_move_channel(
        a,
        ChannelType::Public,
        SECTION_UNREADS,
        &cats,
        &vis(&[a, b]),
    ));
}
