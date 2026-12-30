use std::collections::HashSet;

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory, ChannelType};
use uuid::Uuid;

use super::*;
use crate::sidebar::{
    SECTION_CHANNELS, SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, SECTION_MUTED, SECTION_UNREADS,
    custom_section_id,
};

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

fn src(channel_id: Uuid, channel_type: ChannelType, section_id: &str) -> ChannelDropSource<'_> {
    ChannelDropSource {
        channel_id,
        channel_type,
        section_id,
    }
}

fn tgt(
    category_id: &str,
    channel_id: Option<Uuid>,
    placement: SidebarDropPlacement,
) -> ChannelDropTarget<'_> {
    ChannelDropTarget {
        category_id,
        channel_id,
        placement,
    }
}

fn sample_workspace(
    a: Uuid,
    b: Uuid,
    c: Uuid,
    d: Uuid,
    dm1: Uuid,
) -> (Vec<ChannelCategory>, Vec<String>) {
    let cats = vec![
        make_cat(
            "fav",
            "favorites",
            "Favorites",
            CategorySorting::Default,
            vec![a],
        ),
        make_cat("ops", "custom", "Ops", CategorySorting::Manual, vec![b, c]),
        make_cat(
            "ch",
            "channels",
            "Channels",
            CategorySorting::Default,
            vec![d],
        ),
        make_cat(
            "dm",
            "direct_messages",
            "Direct Messages",
            CategorySorting::Default,
            vec![dm1],
        ),
        make_cat(
            "weird",
            "unknown",
            "Unknown",
            CategorySorting::Default,
            vec![],
        ),
    ];
    let order = vec![
        "fav".to_owned(),
        "ops".to_owned(),
        "ch".to_owned(),
        "dm".to_owned(),
    ];
    (cats, order)
}

#[test]
fn category_drop_validation_rejects_self_unknown_and_into_category() {
    let (cats, _) = sample_workspace(uid(1), uid(2), uid(3), uid(4), uid(5));
    let no_vis: Option<&HashSet<String>> = None;

    for (from, to, placement) in [
        ("fav", "fav", SidebarDropPlacement::Before),
        ("fav", "ops", SidebarDropPlacement::IntoCategory),
        ("weird", "ops", SidebarDropPlacement::Before),
        ("ops", "weird", SidebarDropPlacement::After),
        ("missing", "ops", SidebarDropPlacement::Before),
    ] {
        assert!(!can_drop_category(from, to, placement, &cats, no_vis));
    }
}

#[test]
fn category_drop_validation_respects_visibility_filter() {
    let (cats, _) = sample_workspace(uid(1), uid(2), uid(3), uid(4), uid(5));
    let visible = HashSet::from(["fav".to_owned(), "ops".to_owned()]);

    assert!(!can_drop_category(
        "fav",
        "ch",
        SidebarDropPlacement::Before,
        &cats,
        Some(&visible),
    ));
    assert!(!can_drop_category(
        "ch",
        "fav",
        SidebarDropPlacement::After,
        &cats,
        Some(&visible),
    ));
    assert!(can_drop_category(
        "fav",
        "ops",
        SidebarDropPlacement::After,
        &cats,
        Some(&visible),
    ));
}

#[test]
fn apply_category_drop_reorders_before_after_and_detects_noops() {
    let (cats, mut order) = sample_workspace(uid(1), uid(2), uid(3), uid(4), uid(5));
    let cats: Vec<ChannelCategory> = cats.into_iter().filter(|c| c.id != "weird").collect();

    for (from, to, placement) in [
        ("fav", "ops", SidebarDropPlacement::Before),
        ("ops", "fav", SidebarDropPlacement::After),
        ("ops", "ops", SidebarDropPlacement::Before),
    ] {
        assert!(!apply_category_drop(from, to, placement, &cats, &mut order));
    }
    assert_eq!(order, vec!["fav", "ops", "ch", "dm"]);

    assert!(apply_category_drop(
        "dm",
        "ops",
        SidebarDropPlacement::Before,
        &cats,
        &mut order,
    ));
    assert_eq!(order, vec!["fav", "dm", "ops", "ch"]);

    assert!(apply_category_drop(
        "fav",
        "ops",
        SidebarDropPlacement::After,
        &cats,
        &mut order,
    ));
    assert_eq!(order, vec!["dm", "ops", "fav", "ch"]);
}

#[test]
fn channel_drop_rejects_virtual_sections_and_self_drop() {
    let (a, b, c, d, dm1) = (uid(1), uid(2), uid(3), uid(4), uid(5));
    let (mut cats, _) = sample_workspace(a, b, c, d, dm1);
    let visible = vis(&[a, b, c, d, dm1]);

    for virtual_sec in [SECTION_UNREADS, SECTION_MUTED] {
        let source = src(a, ChannelType::Public, virtual_sec);
        let target = tgt("ops", None, SidebarDropPlacement::IntoCategory);
        assert!(!can_drop_channel(source, target, &cats, &visible));
        assert!(!apply_channel_drop(source, target, &mut cats, &visible));
    }

    let ops_section = custom_section_id("ops");
    let source = src(b, ChannelType::Public, &ops_section);
    assert!(!can_drop_channel(
        source,
        tgt("ops", Some(b), SidebarDropPlacement::Before),
        &cats,
        &visible,
    ));
    assert!(!can_drop_channel(
        source,
        tgt("ops", None, SidebarDropPlacement::IntoCategory),
        &cats,
        &visible,
    ));
}

#[test]
fn channel_drop_rejects_incompatible_and_unknown_categories() {
    let (a, b, c, d, dm1) = (uid(1), uid(2), uid(3), uid(4), uid(5));
    let (cats, _) = sample_workspace(a, b, c, d, dm1);
    let visible = vis(&[a, b, c, d, dm1]);

    let dm_src = src(dm1, ChannelType::Direct, SECTION_DIRECT_MESSAGES);
    for (channel_id, placement) in [
        (None, SidebarDropPlacement::IntoCategory),
        (Some(d), SidebarDropPlacement::Before),
        (Some(d), SidebarDropPlacement::After),
    ] {
        assert!(!can_drop_channel(
            dm_src,
            tgt("ch", channel_id, placement),
            &cats,
            &visible,
        ));
    }

    let pub_src = src(a, ChannelType::Public, SECTION_FAVORITES);
    for cat_id in ["dm", "weird", "missing"] {
        assert!(!can_drop_channel(
            pub_src,
            tgt(cat_id, None, SidebarDropPlacement::IntoCategory),
            &cats,
            &visible,
        ));
    }
}

#[test]
fn channel_drop_reorders_within_manual_category_and_rejects_noops() {
    let (a, b, c) = (uid(1), uid(2), uid(3));
    let mut cats = vec![make_cat(
        "ops",
        "custom",
        "Ops",
        CategorySorting::Manual,
        vec![a, b, c],
    )];
    let visible = vis(&[a, b, c]);
    let ops_sec = custom_section_id("ops");

    assert!(!can_drop_channel(
        src(a, ChannelType::Public, &ops_sec),
        tgt("ops", Some(b), SidebarDropPlacement::Before),
        &cats,
        &visible,
    ));
    assert!(!can_drop_channel(
        src(b, ChannelType::Public, &ops_sec),
        tgt("ops", Some(a), SidebarDropPlacement::After),
        &cats,
        &visible,
    ));

    assert!(apply_channel_drop(
        src(c, ChannelType::Public, &ops_sec),
        tgt("ops", Some(a), SidebarDropPlacement::Before),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[0].channel_ids, vec![c, a, b]);

    assert!(apply_channel_drop(
        src(c, ChannelType::Public, &ops_sec),
        tgt("ops", Some(b), SidebarDropPlacement::After),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[0].channel_ids, vec![a, b, c]);
}

#[test]
fn channel_drop_moves_into_compatible_manual_category_before_and_after() {
    let (a, b, c, d, dm1) = (uid(1), uid(2), uid(3), uid(4), uid(5));
    let (mut cats, _) = sample_workspace(a, b, c, d, dm1);
    let visible = vis(&[a, b, c, d, dm1]);

    assert!(apply_channel_drop(
        src(a, ChannelType::Public, SECTION_FAVORITES),
        tgt("ops", Some(c), SidebarDropPlacement::Before),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[0].channel_ids, Vec::<Uuid>::new());
    assert_eq!(cats[1].channel_ids, vec![b, a, c]);

    assert!(apply_channel_drop(
        src(dm1, ChannelType::Direct, SECTION_DIRECT_MESSAGES),
        tgt("ops", Some(b), SidebarDropPlacement::After),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[3].channel_ids, Vec::<Uuid>::new());
    assert_eq!(cats[1].channel_ids, vec![b, dm1, a, c]);
}

#[test]
fn channel_drop_into_non_manual_category_appends_and_rejects_intra_reorder() {
    let (a, b, c, d, dm1) = (uid(1), uid(2), uid(3), uid(4), uid(5));
    let (mut cats, _) = sample_workspace(a, b, c, d, dm1);
    let visible = vis(&[a, b, c, d, dm1]);
    let ops_sec = custom_section_id("ops");

    assert!(apply_channel_drop(
        src(b, ChannelType::Public, &ops_sec),
        tgt("ch", None, SidebarDropPlacement::IntoCategory),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[1].channel_ids, vec![c]);
    assert_eq!(cats[2].channel_ids, vec![d, b]);
    assert_eq!(cats[2].sorting, CategorySorting::Default);

    assert!(!can_drop_channel(
        src(b, ChannelType::Public, SECTION_CHANNELS),
        tgt("ch", Some(d), SidebarDropPlacement::Before),
        &cats,
        &visible,
    ));

    assert!(apply_channel_drop(
        src(c, ChannelType::Public, &ops_sec),
        tgt("ch", Some(d), SidebarDropPlacement::Before),
        &mut cats,
        &visible,
    ));
    assert_eq!(cats[1].channel_ids, Vec::<Uuid>::new());
    assert_eq!(cats[2].channel_ids, vec![d, b, c]);
}
