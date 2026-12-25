use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::{ChannelGroup, ChannelMember, ChannelStats, ChannelType, PendingGuestInvite},
    user::User,
};
use serde_json::json;
use uuid::Uuid;

use super::{
    CHANNEL_MEMBERS_PAGE_SIZE, ChannelInfoSnapshot, ChannelInfoTab, ChannelMemberEntry,
    ChannelMembersView, MEMBER_SEARCH_HINT_THRESHOLD, build_channel_files_query,
    can_cancel_pending_guest, can_manage_channel_members, can_remove_channel_member,
    can_toggle_member_admin, group_channel_members,
};
use crate::search::FileTypeFilter;

fn make_member(
    channel_id: Uuid,
    user_id: Uuid,
    roles: &str,
    scheme_admin: bool,
    scheme_guest: bool,
) -> Result<ChannelMember, serde_json::Error> {
    serde_json::from_value(json!({
        "channel_id": channel_id,
        "user_id": user_id,
        "roles": roles,
        "scheme_user": !scheme_guest,
        "scheme_admin": scheme_admin,
        "scheme_guest": scheme_guest,
    }))
}

fn make_user(
    id: Uuid,
    username: &str,
    nickname: Option<&str>,
    first_name: Option<&str>,
    last_name: Option<&str>,
) -> Result<User, serde_json::Error> {
    serde_json::from_value(json!({
        "id": id,
        "username": username,
        "nickname": nickname,
        "first_name": first_name,
        "last_name": last_name,
    }))
}

fn make_entry(
    ch_id: Uuid,
    uid: Uuid,
    username: &str,
    admin: bool,
    guest: bool,
) -> Result<ChannelMemberEntry, serde_json::Error> {
    let roles = if admin {
        "channel_user channel_admin"
    } else if guest {
        "channel_guest"
    } else {
        "channel_user"
    };
    Ok(ChannelMemberEntry::from_parts(
        make_member(ch_id, uid, roles, admin, guest)?,
        Some(make_user(uid, username, None, None, None)?),
        guest,
    ))
}

fn make_group(id: &str, name: &str, display_name: &str) -> ChannelGroup {
    ChannelGroup {
        id: id.to_owned(),
        name: name.to_owned(),
        display_name: display_name.to_owned(),
        description: String::new(),
        member_count: 5,
        allow_reference: true,
    }
}

fn make_pending(
    id: &str,
    email: &str,
    first: Option<&str>,
    last: Option<&str>,
) -> PendingGuestInvite {
    PendingGuestInvite {
        id: id.to_owned(),
        email: email.to_owned(),
        first_name: first.map(str::to_owned),
        last_name: last.map(str::to_owned),
        created_at: None,
        create_at: 0,
        channels: Vec::new(),
    }
}

fn make_stats(channel_id: Uuid, member_count: u64, guest_count: u64) -> ChannelStats {
    ChannelStats {
        channel_id,
        member_count,
        guest_count,
        pinnedpost_count: 1,
        files_count: 4,
    }
}

#[test]
fn channel_info_tab_cycles_forward_and_backward() {
    assert_eq!(ChannelInfoTab::default(), ChannelInfoTab::Info);
    assert_eq!(ChannelInfoTab::Info.next(), ChannelInfoTab::Members);
    assert_eq!(ChannelInfoTab::Members.next(), ChannelInfoTab::Files);
    assert_eq!(ChannelInfoTab::Files.next(), ChannelInfoTab::Info);
    assert_eq!(ChannelInfoTab::Info.prev(), ChannelInfoTab::Files);
    assert_eq!(ChannelInfoTab::Files.prev(), ChannelInfoTab::Members);
    assert_eq!(ChannelInfoTab::Members.prev(), ChannelInfoTab::Info);
    assert_eq!(CHANNEL_MEMBERS_PAGE_SIZE, 60);
    assert_eq!(MEMBER_SEARCH_HINT_THRESHOLD, 20);
}

#[test]
fn member_entry_helpers_resolve_guest_admin_and_fallback_label() -> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(1);
    let uid1 = Uuid::from_u128(10);
    let uid2 = Uuid::from_u128(20);

    let admin_entry = ChannelMemberEntry::from_parts(
        make_member(ch_id, uid1, "channel_user channel_admin", true, false)?,
        Some(make_user(uid1, "alice", Some("Alice A."), None, None)?),
        false,
    );
    assert_eq!(admin_entry.user_id(), uid1);
    assert!(admin_entry.is_admin());
    assert!(!admin_entry.is_guest);
    assert_eq!(admin_entry.username(), Some("alice"));
    assert_eq!(admin_entry.display_label(), "Alice A.");

    let guest_from_list = ChannelMemberEntry::from_parts(
        make_member(ch_id, uid2, "channel_user", false, false)?,
        None,
        true,
    );
    assert!(guest_from_list.is_guest);
    assert!(!guest_from_list.is_admin());
    assert_eq!(guest_from_list.username(), None);
    assert_eq!(guest_from_list.display_label(), uid2.to_string());
    Ok(())
}

fn member_ids(entries: &[&ChannelMemberEntry]) -> Vec<Uuid> {
    entries.iter().map(|m| m.user_id()).collect()
}

#[test]
fn group_channel_members_partitions_sorts_and_hides_pending_guests_for_guests()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let (u_zoe, u_amy, u_bob, u_rene) = (
        Uuid::from_u128(1),
        Uuid::from_u128(2),
        Uuid::from_u128(3),
        Uuid::from_u128(4),
    );
    let members = vec![
        make_entry(ch, u_zoe, "zoe", true, false)?,
        make_entry(ch, u_amy, "amy", true, false)?,
        make_entry(ch, u_rene, "rdupont", false, false)?,
        make_entry(ch, u_bob, "bob", false, false)?,
    ];
    let groups = vec![
        make_group("g2", "platform", "Platform"),
        make_group("g1", "design", "Design"),
    ];
    let pending = vec![
        make_pending("p2", "z@example.com", Some("Zed"), None),
        make_pending("p1", "a@example.com", Some("Héloïse"), Some("Martin")),
    ];
    let view = ChannelMembersView {
        query: "",
        channel_kind: ChannelType::Public,
        viewer_is_guest: false,
    };
    let g = group_channel_members(&members, &groups, &pending, view);
    assert_eq!(member_ids(&g.admins), vec![u_amy, u_zoe]);
    assert_eq!(member_ids(&g.members), vec![u_bob, u_rene]);
    assert_eq!(g.groups[0].id, "g1");
    assert_eq!(g.groups[1].id, "g2");
    assert_eq!(g.pending_guests[0].id, "p1");
    assert_eq!(g.pending_guests[1].id, "p2");
    assert_eq!(g.total_count(), 8);

    let guest_view = group_channel_members(
        &members,
        &groups,
        &pending,
        ChannelMembersView {
            viewer_is_guest: true,
            ..view
        },
    );
    assert_eq!(guest_view.pending_guests.len(), 0);
    assert_eq!(guest_view.total_count(), 6);
    Ok(())
}

#[test]
fn group_channel_members_flattens_dm_and_gm_without_admins_groups_or_pending()
-> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(1);
    let (u1, u2) = (Uuid::from_u128(11), Uuid::from_u128(12));
    let members = vec![
        make_entry(ch_id, u1, "bob", true, false)?,
        make_entry(ch_id, u2, "alice", false, false)?,
    ];
    let groups = vec![make_group("g1", "ops", "Ops")];
    let pending = vec![make_pending("p1", "guest@example.com", None, None)];

    for kind in [ChannelType::Direct, ChannelType::Group] {
        let grouped = group_channel_members(
            &members,
            &groups,
            &pending,
            ChannelMembersView {
                query: "",
                channel_kind: kind,
                viewer_is_guest: false,
            },
        );
        assert_eq!(grouped.admins.len(), 0);
        assert_eq!(grouped.groups.len(), 0);
        assert_eq!(grouped.pending_guests.len(), 0);
        let ids: Vec<Uuid> = grouped.members.iter().map(|m| m.user_id()).collect();
        assert_eq!(ids, vec![u2, u1]);
    }
    Ok(())
}

#[test]
fn group_channel_members_filters_diacritic_insensitively() -> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(1);
    let (u_rene, u_claire) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let members = vec![
        ChannelMemberEntry::from_parts(
            make_member(ch_id, u_rene, "channel_user", false, false)?,
            Some(make_user(
                u_rene,
                "rdupont",
                None,
                Some("René"),
                Some("Dupont"),
            )?),
            false,
        ),
        make_entry(ch_id, u_claire, "claire", false, false)?,
    ];
    let groups = vec![make_group("g1", "securite", "Sécurité")];
    let pending = vec![make_pending(
        "p1",
        "heloise@example.com",
        Some("Héloïse"),
        Some("Lévêque"),
    )];

    let run = |query| {
        group_channel_members(
            &members,
            &groups,
            &pending,
            ChannelMembersView {
                query,
                channel_kind: ChannelType::Public,
                viewer_is_guest: false,
            },
        )
    };
    let by_name = run("rene dupont");
    assert_eq!(by_name.members.len(), 1);
    assert_eq!(by_name.members[0].user_id(), u_rene);
    assert_eq!(by_name.groups.len(), 0);
    assert_eq!(by_name.pending_guests.len(), 0);

    assert_eq!(run("securite").groups.len(), 1);
    assert_eq!(run("heloise leveque").pending_guests.len(), 1);
    Ok(())
}

#[test]
fn eligibility_rules_enforce_channel_kind_and_guest_constraints() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let other = make_entry(ch, Uuid::from_u128(20), "other", false, false)?;
    let guest = make_entry(ch, Uuid::from_u128(30), "guest", false, true)?;

    assert!(can_manage_channel_members(ChannelType::Public, false));
    assert!(can_manage_channel_members(ChannelType::Private, false));
    assert!(!can_manage_channel_members(ChannelType::Public, true));
    assert!(!can_manage_channel_members(ChannelType::Direct, false));
    assert!(!can_manage_channel_members(ChannelType::Group, false));

    assert!(can_toggle_member_admin(ChannelType::Public, false, &other));
    assert!(!can_toggle_member_admin(ChannelType::Public, false, &guest));
    assert!(!can_toggle_member_admin(ChannelType::Public, true, &other));
    assert!(!can_toggle_member_admin(ChannelType::Direct, false, &other));

    assert!(can_cancel_pending_guest(ChannelType::Public, false));
    assert!(!can_cancel_pending_guest(ChannelType::Public, true));
    assert!(!can_cancel_pending_guest(ChannelType::Direct, false));
    Ok(())
}

#[test]
fn can_remove_channel_member_blocks_self_guests_and_dm_gm() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let viewer = Uuid::from_u128(10);
    let self_entry = make_entry(ch, viewer, "me", true, false)?;
    let other = make_entry(ch, Uuid::from_u128(20), "other", false, false)?;
    let guest = make_entry(ch, Uuid::from_u128(30), "guest", false, true)?;

    assert!(can_remove_channel_member(
        ChannelType::Public,
        false,
        viewer,
        &other
    ));
    assert!(can_remove_channel_member(
        ChannelType::Public,
        false,
        viewer,
        &guest
    ));
    assert!(!can_remove_channel_member(
        ChannelType::Public,
        false,
        viewer,
        &self_entry
    ));
    assert!(!can_remove_channel_member(
        ChannelType::Public,
        true,
        viewer,
        &other
    ));
    assert!(!can_remove_channel_member(
        ChannelType::Group,
        false,
        viewer,
        &other
    ));
    Ok(())
}

#[test]
fn build_channel_files_query_combines_channel_and_file_type_filter() {
    assert_eq!(build_channel_files_query("", FileTypeFilter::All), None);
    assert_eq!(
        build_channel_files_query("   ", FileTypeFilter::Images),
        None
    );
    assert_eq!(
        build_channel_files_query("  general  ", FileTypeFilter::All),
        Some("in:general".to_owned())
    );
    let docs = build_channel_files_query("general", FileTypeFilter::Documents);
    assert!(docs.as_deref().is_some_and(|q| {
        q.starts_with("in:general ") && q.contains("ext:pdf") && q.contains("ext:md")
    }));
    let images = build_channel_files_query("design", FileTypeFilter::Images);
    assert!(images.as_deref().is_some_and(|q| {
        q.starts_with("in:design ") && q.contains("ext:png") && q.contains("ext:svg")
    }));
}

#[test]
fn snapshot_merge_members_page_deduplicates_and_updates_pagination() -> Result<(), serde_json::Error>
{
    let ch_id = Uuid::from_u128(1);
    let (u1, u2) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let mut snap = ChannelInfoSnapshot {
        channel_id: ch_id,
        stats: make_stats(ch_id, 2, 0),
        members: vec![make_entry(ch_id, u1, "alice", true, false)?],
        guest_ids: HashSet::new(),
        members_page: 0,
        members_has_more: true,
        groups: Vec::new(),
        pending_guests: Vec::new(),
    };

    let updated_u1 = ChannelMemberEntry::from_parts(
        make_member(ch_id, u1, "channel_user channel_admin", true, false)?,
        Some(make_user(u1, "alice", Some("Alice Updated"), None, None)?),
        false,
    );
    snap.merge_members_page(
        vec![updated_u1, make_entry(ch_id, u2, "bob", false, false)?],
        1,
        false,
    );
    assert_eq!(snap.members.len(), 2);
    assert_eq!(snap.members_page, 1);
    assert!(!snap.members_has_more);
    assert_eq!(snap.members[0].display_label(), "Alice Updated");
    Ok(())
}

#[test]
fn snapshot_mutations_update_roles_counts_and_pending_guests() -> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(1);
    let (u1, u2, u3) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    let mut snap = ChannelInfoSnapshot {
        channel_id: ch_id,
        stats: make_stats(ch_id, 2, 0),
        members: vec![
            make_entry(ch_id, u1, "alice", true, false)?,
            make_entry(ch_id, u2, "bob", false, false)?,
        ],
        guest_ids: HashSet::new(),
        members_page: 0,
        members_has_more: false,
        groups: Vec::new(),
        pending_guests: vec![make_pending("inv-1", "a@example.com", None, None)],
    };

    assert!(snap.set_member_admin(u1, false));
    assert!(!snap.members[0].is_admin());
    assert!(!snap.members[0].member.roles.contains("channel_admin"));

    assert!(snap.set_member_admin(u2, true));
    assert!(snap.members[1].is_admin());
    assert!(!snap.set_member_admin(Uuid::from_u128(999), true));

    assert!(snap.upsert_member(make_entry(ch_id, u3, "guest1", false, true)?));
    assert_eq!(snap.stats.member_count, 3);
    assert_eq!(snap.stats.guest_count, 1);
    assert!(snap.guest_ids.contains(&u3));

    assert!(snap.remove_member(u3));
    assert!(!snap.remove_member(u3));
    assert_eq!(snap.stats.member_count, 2);
    assert_eq!(snap.stats.guest_count, 0);
    assert!(!snap.guest_ids.contains(&u3));

    assert!(snap.remove_pending_guest("inv-1"));
    assert!(!snap.remove_pending_guest("inv-1"));
    assert_eq!(snap.pending_guests.len(), 0);
    Ok(())
}
