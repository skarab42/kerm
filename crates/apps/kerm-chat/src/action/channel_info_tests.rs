//! Unit and reducer tests for the Channel Info & Members panel (`Ctrl+Alt+I`, `/info`, `/members`).

use std::collections::HashSet;

use kerm_chat_api::{
    FileSearchResults,
    models::{
        channel::{
            Channel, ChannelCategory, ChannelGroup, ChannelMember, ChannelStats, ChannelType,
            PendingGuestInvite,
        },
        post::FileInfo,
        server::Server,
        user::{CurrentUser, User},
    },
};
use kerm_chat_core::{
    channel_info::{ChannelInfoSnapshot, ChannelInfoTab, ChannelMemberEntry},
    loader::SEARCH_PAGE_SIZE,
    search::FileTypeFilter,
    sidebar::SidebarMenuAction,
};
use kerm_chat_rt::{
    EVENT_CHANNEL_GROUP_ADDED, EVENT_CHANNEL_GROUP_REMOVED, EVENT_CHANNEL_MEMBER_UPDATED,
    EVENT_CHANNEL_UPDATED, EventScope, RealtimeEvent,
};
use kerm_tui::{
    ChordEventExt, DispatchOutcome, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    action::{
        Action, ChannelInfoAction, ChannelInfoEffect, ChannelInfoFailureKind, ChannelInfoOrigin,
        Effect, MediaEffect, PostEffect, QueryEffect, params::CopyKind, reduce,
    },
    keymap::{ChatGlobalAction, ChatKeymap},
    state::{
        ADD_MEMBER_DEBOUNCE_TICKS, AppState, ChannelInfoConfirm, FocusPane, LoadStatus, Overlay,
    },
    test_helpers::render_app_to_string,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl_alt(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::ALT)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::ALT)
}

pub(crate) fn make_test_user(id: u128, username: &str, nickname: &str) -> User {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "username": username,
        "nickname": nickname,
    }))
    .unwrap_or_else(|err| unreachable!("valid user fixture: {err}"))
}

pub(crate) fn make_test_member(channel_id: Uuid, user_id: Uuid, admin: bool) -> ChannelMember {
    serde_json::from_value(json!({
        "channel_id": channel_id,
        "user_id": user_id,
        "roles": if admin { "channel_user channel_admin" } else { "channel_user" },
        "scheme_user": true,
        "scheme_admin": admin,
    }))
    .unwrap_or_else(|err| unreachable!("valid member fixture: {err}"))
}

fn make_channel(id: u128, kind: &str, name: &str, display: &str) -> Channel {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(100),
        "type": kind,
        "name": name,
        "display_name": display,
        "header": "Ship weekly releases",
        "purpose": "Engineering coordination",
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"))
}

pub(crate) fn setup_channel_info_state(viewer_roles: &str, channel_kind: &str) -> AppState {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    let ch_id = Uuid::from_u128(10);
    let other_ch_id = Uuid::from_u128(11);
    state.servers = vec![
        serde_json::from_value::<Server>(json!({
            "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme",
            "team_id": Uuid::from_u128(100),
        }))
        .unwrap_or_else(|err| unreachable!("valid server: {err}")),
    ];
    state.me = Some(
        serde_json::from_value::<CurrentUser>(json!({
            "id": Uuid::from_u128(99), "user_id": 99, "username": "alice", "roles": viewer_roles,
        }))
        .unwrap_or_else(|err| unreachable!("valid current user: {err}")),
    );
    state.channels = vec![
        make_channel(10, channel_kind, "general", "General"),
        make_channel(11, "O", "random", "Random"),
    ];
    state
        .members
        .insert(ch_id, make_test_member(ch_id, Uuid::from_u128(99), true));
    state.categories = serde_json::from_value::<Vec<ChannelCategory>>(json!([
        {"id": "fav-1", "type": "favorites", "display_name": "Favorites", "channel_ids": [], "muted": false},
        {"id": "ch-1", "type": "channels", "display_name": "Channels", "channel_ids": [ch_id, other_ch_id], "muted": false}
    ]))
    .unwrap_or_else(|err| unreachable!("valid categories: {err}"));
    state.category_order = vec!["fav-1".to_owned(), "ch-1".to_owned()];
    state.active_channel_id = Some(ch_id);
    state.rebuild_sidebar();
    state
}

pub(crate) fn setup_preview_channel_info_state() -> (AppState, Uuid) {
    let mut state = setup_channel_info_state("system_user", "O");
    let preview_id = Uuid::from_u128(50);
    let preview_ch = make_channel(50, "O", "announcements", "Announcements");
    state.preview_channel = Some(preview_ch);
    state.active_channel_id = Some(preview_id);
    (state, preview_id)
}

pub(crate) fn sample_channel_info_snapshot(
    channel_id: Uuid,
    has_more: bool,
) -> ChannelInfoSnapshot {
    let guest_id = Uuid::from_u128(201);
    let members = vec![
        ChannelMemberEntry::from_parts(
            make_test_member(channel_id, Uuid::from_u128(99), true),
            Some(make_test_user(99, "alice", "Alice Admin")),
            false,
        ),
        ChannelMemberEntry::from_parts(
            make_test_member(channel_id, Uuid::from_u128(200), false),
            Some(make_test_user(200, "bob", "Bob Builder")),
            false,
        ),
        ChannelMemberEntry::from_parts(
            make_test_member(channel_id, guest_id, false),
            Some(make_test_user(201, "ext_carol", "Carol Guest")),
            true,
        ),
    ];
    ChannelInfoSnapshot {
        channel_id,
        stats: ChannelStats {
            channel_id,
            member_count: 3,
            guest_count: 1,
            pinnedpost_count: 2,
            files_count: 5,
        },
        members,
        guest_ids: HashSet::from([guest_id]),
        members_page: 0,
        members_has_more: has_more,
        groups: vec![ChannelGroup {
            id: "grp-1".to_owned(),
            name: "platform".to_owned(),
            display_name: "Platform Team".to_owned(),
            description: String::new(),
            member_count: 4,
            allow_reference: true,
        }],
        pending_guests: vec![PendingGuestInvite {
            id: "inv-1".to_owned(),
            email: "guest@partner.example".to_owned(),
            first_name: Some("Pat".to_owned()),
            last_name: None,
            create_at: 1_700_000_000_000,
            created_at: None,
            channels: Vec::new(),
        }],
    }
}

fn origin(generation: u64, channel_id: Uuid) -> ChannelInfoOrigin {
    ChannelInfoOrigin {
        generation,
        channel_id,
    }
}

fn open_with_snapshot(state: &mut AppState, tab: ChannelInfoTab, has_more: bool) {
    let ch_id = state.active_channel_id.unwrap_or_else(Uuid::nil);
    let _ = reduce(state, Action::Key(ctrl_alt('i')));
    if tab == ChannelInfoTab::Members {
        let _ = reduce(state, Action::Key(key(KeyCode::Tab)));
    }
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::ChannelInfo(ChannelInfoAction::SnapshotLoaded {
            origin: origin(generation, ch_id),
            snapshot: Box::new(sample_channel_info_snapshot(ch_id, has_more)),
        }),
    );
}

#[test]
fn toggle_channel_info_is_bound_across_all_presets_and_toggles_modal() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, ctrl_alt('i')),
            DispatchOutcome::Matched(ChatGlobalAction::ToggleChannelInfo)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.global, alt(KeyCode::Char('i'))),
            DispatchOutcome::Matched(ChatGlobalAction::ToggleChannelInfo)
        );
    }

    let mut state = setup_channel_info_state("system_user", "O");
    let effects = reduce(&mut state, Action::Key(alt(KeyCode::Char('i'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Info && m.loading
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadChannelInfo {
            target,
            channel_kind: ChannelType::Public,
            viewer_is_guest: false,
        }) if target.channel_id == Uuid::from_u128(10)
    )));

    let _ = reduce(&mut state, Action::Key(ctrl_alt('i')));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn slash_info_members_and_sidebar_action_open_expected_tabs() {
    let mut state = setup_channel_info_state("system_user", "O");
    state.focus = FocusPane::Composer;
    state.composer.insert_str("/info");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Info
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadChannelInfo { .. })
    )));
    state.dismiss_overlay();

    state.composer.insert_str("/members");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Members
    ));
    state.dismiss_overlay();

    state.focus = FocusPane::Sidebar;
    let ch_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(10)))
        .unwrap_or(0);
    state.selected_row = ch_row;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let info_idx = match &state.overlay {
        Overlay::SidebarActions(modal) => modal
            .actions
            .iter()
            .position(|a| *a == SidebarMenuAction::ChannelInfo),
        _ => None,
    };
    assert!(info_idx.is_some());
    if let Overlay::SidebarActions(modal) = &mut state.overlay {
        modal.selected = info_idx.unwrap_or(0);
    }
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.channel_id == Uuid::from_u128(10)
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadChannelInfo { .. })
    )));
}

#[test]
fn tab_switching_and_info_quick_actions_work() {
    let mut state = setup_channel_info_state("system_user", "O");
    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);

    let _ = reduce(&mut state, Action::Key(alt(KeyCode::Char('2'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Members
    ));
    let _ = reduce(&mut state, Action::Key(alt(KeyCode::Char('1'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Info
    ));

    let fav_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        fav_effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::UpdateCategories(_))))
    );

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let mute_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        mute_effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::UpdateChannelNotifyProps(_))))
    );

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let copy_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(copy_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: CopyKind::ChannelPermalink,
        }) if text == "https://acme.kchat.infomaniak.com/acme/channels/general"
    )));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Up)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::ChannelNotify(_)));
}

#[test]
fn members_filter_esc_layered_dismiss_and_pagination_work() {
    let mut state = setup_channel_info_state("system_user", "O");
    open_with_snapshot(&mut state, ChannelInfoTab::Members, true);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('/'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('b'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('o'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.filter_focused && m.filter_query == "bo"
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if !m.filter_focused && m.filter_query.is_empty()
    ));

    let mut page_loaded = false;
    for _ in 0..4 {
        let effects = reduce(&mut state, Action::Key(key(KeyCode::Down)));
        if effects.iter().any(|e| {
            matches!(
                e,
                Effect::ChannelInfo(ChannelInfoEffect::LoadChannelMembersPage { page: 1, .. })
            )
        }) {
            let new_user = make_test_user(300, "dave", "Dave Fourth");
            let entry = ChannelMemberEntry::from_parts(
                make_test_member(Uuid::from_u128(10), new_user.id, false),
                Some(new_user),
                false,
            );
            let generation = state.workspace_generation;
            let _ = reduce(
                &mut state,
                Action::ChannelInfo(ChannelInfoAction::MembersPageLoaded {
                    origin: origin(generation, Uuid::from_u128(10)),
                    page: 1,
                    entries: vec![entry],
                    has_more: false,
                }),
            );
            page_loaded = true;
            break;
        }
    }
    assert!(page_loaded);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
}

fn open_members_ready() -> (AppState, Uuid, u64) {
    let mut state = setup_channel_info_state("system_user", "O");
    let ch_id = Uuid::from_u128(10);
    let generation = state.workspace_generation;
    open_with_snapshot(&mut state, ChannelInfoTab::Members, false);
    (state, ch_id, generation)
}

fn load_add_member_candidates(
    state: &mut AppState,
    generation: u64,
    ch_id: Uuid,
    users: Vec<User>,
) {
    let request_id = match &state.overlay {
        Overlay::ChannelInfo(m) => m.add_member.as_ref().map_or(0, |a| a.request_id),
        _ => 0,
    };
    let _ = reduce(
        state,
        Action::ChannelInfo(ChannelInfoAction::AddMemberCandidatesLoaded {
            origin: origin(generation, ch_id),
            request_id,
            users,
        }),
    );
}

#[test]
fn add_member_debounces_excludes_existing_and_inserts_member() {
    let (mut state, ch_id, generation) = open_members_ready();
    let open_effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(open_effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::SearchAddMemberUsers { .. })
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('e'))));
    assert!((0..=ADD_MEMBER_DEBOUNCE_TICKS).any(|_| {
        reduce(&mut state, Action::Tick).iter().any(|e| {
            matches!(e, Effect::ChannelInfo(ChannelInfoEffect::SearchAddMemberUsers { query, .. }) if query == "e")
        })
    }));

    let eve = make_test_user(400, "eve", "Eve Newcomer");
    load_add_member_candidates(
        &mut state,
        generation,
        ch_id,
        vec![make_test_user(200, "bob", "Bob Builder"), eve.clone()],
    );
    let add_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(add_effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::AddChannelMember { user, .. }) if user.0.id == eve.id
    )));
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::MemberAdded {
            origin: origin(generation, ch_id),
            member: Box::new(make_test_member(ch_id, eve.id, false)),
            user: Box::new(eve),
        }),
    );
    assert_eq!(state.channel_member_counts.get(&ch_id), Some(&4));
}

#[test]
fn add_member_ignores_enter_while_debouncing_or_loading() {
    let (mut state, ch_id, generation) = open_members_ready();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    load_add_member_candidates(
        &mut state,
        generation,
        ch_id,
        vec![make_test_user(400, "eve", "Eve Newcomer")],
    );
    // Typing enters debounce window -> Enter must be ignored.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Enter))),
        Vec::new()
    );
    // Ticking through debounce starts loading -> Enter must still be ignored.
    for _ in 0..=ADD_MEMBER_DEBOUNCE_TICKS {
        let _ = reduce(&mut state, Action::Tick);
    }
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.add_member.as_ref().is_some_and(|a| a.loading)
    ));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Enter))),
        Vec::new()
    );
}

#[test]
fn toggle_admin_role_flow_works() {
    let (mut state, ch_id, generation) = open_members_ready();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.members_selected = 2;
    }
    assert!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('r'))))
            .iter()
            .any(|e| matches!(
                e,
                Effect::ChannelInfo(ChannelInfoEffect::SetChannelMemberAdmin { user_id, is_admin: true, .. })
                if *user_id == Uuid::from_u128(200)
            ))
    );
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::MemberAdminUpdated {
            origin: origin(generation, ch_id),
            user_id: Uuid::from_u128(200),
            is_admin: true,
            label: "Bob Builder".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.snapshot.as_ref().is_some_and(|s| {
            s.members.iter().any(|e| e.user_id() == Uuid::from_u128(200) && e.is_admin())
        })
    ));
}

#[test]
fn remove_member_confirm_flow_works() {
    let (mut state, ch_id, generation) = open_members_ready();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.members_selected = 2;
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if matches!(&m.pending_confirm, Some(ChannelInfoConfirm::RemoveMember { .. }))
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Delete)));
    assert!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('y'))))
            .iter()
            .any(|e| matches!(
                e,
                Effect::ChannelInfo(ChannelInfoEffect::RemoveChannelMember { user_id, .. })
                if *user_id == Uuid::from_u128(200)
            ))
    );
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::MemberRemoved {
            origin: origin(generation, ch_id),
            user_id: Uuid::from_u128(200),
            label: "Bob Builder".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.snapshot.as_ref().is_some_and(|s| s.members.len() == 2)
    ));
    assert_eq!(state.channel_member_counts.get(&ch_id), Some(&2));
}

#[test]
fn cancel_pending_guest_confirm_flow_works() {
    let (mut state, ch_id, generation) = open_members_ready();

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.members_selected = 4;
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
    let cancel_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(cancel_effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::CancelPendingGuestInvite { invite_id, .. })
        if invite_id == "inv-1"
    )));
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::PendingGuestCancelled {
            origin: origin(generation, ch_id),
            invite_id: "inv-1".to_owned(),
            email: "guest@partner.example".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.snapshot.as_ref().is_some_and(|s| s.pending_guests.is_empty())
    ));
}

#[test]
fn guest_viewer_and_dm_channel_block_member_mutations() {
    for (roles, kind) in [("system_guest", "O"), ("system_user", "D")] {
        let mut state = setup_channel_info_state(roles, kind);
        open_with_snapshot(&mut state, ChannelInfoTab::Members, false);
        assert_eq!(
            reduce(&mut state, Action::Key(key(KeyCode::Char('a')))),
            Vec::new()
        );
        assert_eq!(
            reduce(&mut state, Action::Key(key(KeyCode::Char('r')))),
            Vec::new()
        );
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
        assert!(matches!(
            &state.overlay,
            Overlay::ChannelInfo(m) if m.add_member.is_none() && m.pending_confirm.is_none()
        ));
    }
}

#[test]
fn stale_responses_are_rejected() {
    let mut state = setup_channel_info_state("system_user", "O");
    let ch_id = Uuid::from_u128(10);
    let other_ch = Uuid::from_u128(11);
    let generation = state.workspace_generation;
    let _ = reduce(&mut state, Action::Key(ctrl_alt('i')));
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::SnapshotLoaded {
            origin: origin(generation + 99, ch_id),
            snapshot: Box::new(sample_channel_info_snapshot(ch_id, false)),
        }),
    );
    for (target, kind) in [
        (other_ch, ChannelInfoFailureKind::Snapshot),
        (other_ch, ChannelInfoFailureKind::MembersPage),
        (
            ch_id,
            ChannelInfoFailureKind::AddMemberSearch { request_id: 999 },
        ),
    ] {
        let _ = reduce(
            &mut state,
            Action::ChannelInfo(ChannelInfoAction::Failed {
                origin: origin(generation, target),
                kind,
                message: "stale".to_owned(),
            }),
        );
    }
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.snapshot.is_none() && m.error.is_none() && m.loading
    ));
    assert!(state.banner.is_none());
}

#[test]
fn background_snapshot_refresh_failure_surfaces_banner() {
    let (mut state, ch_id, generation) = open_members_ready();
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::Failed {
            origin: origin(generation, ch_id),
            kind: ChannelInfoFailureKind::Snapshot,
            message: "refresh failed".to_owned(),
        }),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text == "refresh failed")
    );
}

#[test]
fn shifted_slash_and_plus_work_on_members_tab() {
    let (mut state, _, _) = open_members_ready();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('/'), Modifiers::SHIFT)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.filter_focused
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('+'), Modifiers::SHIFT)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.add_member.is_some()
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::SearchAddMemberUsers { .. })
    )));
}

fn emit_channel_realtime(
    state: &mut AppState,
    generation: u64,
    event_name: &str,
    data: serde_json::Value,
) -> Vec<Effect> {
    reduce(
        state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                event_name: event_name.to_owned(),
                channel: None,
                data: Some(data),
            },
        },
    )
}

fn has_channel_info_reload(effects: &[Effect], expected_id: Option<Uuid>) -> bool {
    effects.iter().any(|e| match e {
        Effect::ChannelInfo(ChannelInfoEffect::LoadChannelInfo { target, .. }) => {
            expected_id.is_none_or(|id| target.channel_id == id)
        }
        _ => false,
    })
}

fn open_realtime_channel_info_state() -> (AppState, Uuid, Uuid, u64) {
    let mut state = setup_channel_info_state("system_user", "O");
    let ch_id = Uuid::from_u128(10);
    let other_ch_id = Uuid::from_u128(11);
    let generation = state.workspace_generation;
    let _ = reduce(&mut state, Action::Key(ctrl_alt('i')));
    (state, ch_id, other_ch_id, generation)
}

#[test]
fn realtime_group_events_refresh_matching_open_modal_only() {
    let (mut state, ch_id, other_ch_id, generation) = open_realtime_channel_info_state();

    for name in [EVENT_CHANNEL_GROUP_ADDED, EVENT_CHANNEL_GROUP_REMOVED] {
        let effects =
            emit_channel_realtime(&mut state, generation, name, json!({ "channel_id": ch_id }));
        assert!(has_channel_info_reload(&effects, Some(ch_id)));
    }
    let other_effects = emit_channel_realtime(
        &mut state,
        generation,
        EVENT_CHANNEL_GROUP_ADDED,
        json!({ "channel_id": other_ch_id }),
    );
    assert!(!has_channel_info_reload(&other_effects, None));
}

#[test]
fn realtime_nested_channel_events_refresh_matching_open_modal_only() {
    let (mut state, ch_id, other_ch_id, generation) = open_realtime_channel_info_state();

    for (event_name, matching, non_matching) in [
        (
            EVENT_CHANNEL_UPDATED,
            json!({ "channel": json!({ "id": ch_id, "display_name": "General" }).to_string() }),
            json!({ "channel": json!({ "id": other_ch_id, "display_name": "Random" }).to_string() }),
        ),
        (
            EVENT_CHANNEL_MEMBER_UPDATED,
            json!({ "channelMember": json!({ "channel_id": ch_id }).to_string() }),
            json!({ "channelMember": { "channel_id": other_ch_id } }),
        ),
    ] {
        let hit = emit_channel_realtime(&mut state, generation, event_name, matching);
        assert!(has_channel_info_reload(&hit, Some(ch_id)));
        let miss = emit_channel_realtime(&mut state, generation, event_name, non_matching);
        assert!(!has_channel_info_reload(&miss, None));
    }
}

#[test]
fn mouse_click_switches_tabs_and_closes_outside_modal() -> Result<(), std::convert::Infallible> {
    let left_click = |column, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: Modifiers::NONE,
        })
    };
    let mut state = setup_channel_info_state("system_user", "O");
    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);
    let _ = render_app_to_string(&state, 120, 36)?;
    let members_tab = state.layout.get().channel_info_tabs[1];
    assert!(members_tab.width > 0);

    let _ = reduce(&mut state, left_click(members_tab.x + 1, members_tab.y));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Members
    ));

    let _ = reduce(&mut state, left_click(0, 0));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

pub(crate) fn make_test_file(
    id: &str,
    name: &str,
    extension: &str,
    mime_type: &str,
    post_id: Option<Uuid>,
) -> FileInfo {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "extension": extension,
        "mime_type": mime_type,
        "size": 4096,
        "user_id": Uuid::from_u128(99),
        "channel_id": Uuid::from_u128(10),
        "post_id": post_id,
        "create_at": 1_710_000_000_000_i64,
    }))
    .unwrap_or_else(|err| unreachable!("valid file fixture: {err}"))
}

fn make_file_results(files: Vec<FileInfo>, has_limitation: bool) -> FileSearchResults {
    let order = files.iter().map(|f| f.id.clone()).collect();
    let file_infos = files.into_iter().map(|f| (f.id.clone(), f)).collect();
    FileSearchResults {
        order,
        file_infos,
        next_file_info_id: None,
        prev_file_info_id: None,
        has_limitation,
    }
}

fn find_files_request_id(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|e| match e {
            Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(p)) => Some(p.request_id),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("expected LoadFilesPage effect"))
}

fn deliver_files_page(
    state: &mut AppState,
    request_id: u64,
    page: u32,
    files: Vec<FileInfo>,
    has_limitation: bool,
) {
    let origin = ChannelInfoOrigin {
        generation: state.workspace_generation,
        channel_id: Uuid::from_u128(10),
    };
    let _ = reduce(
        state,
        Action::ChannelInfo(ChannelInfoAction::FilesPageLoaded {
            origin,
            request_id,
            page,
            results: Box::new(make_file_results(files, has_limitation)),
            users: Vec::new(),
        }),
    );
}

#[test]
fn files_tab_lazy_loads_and_filter_switch_reloads() {
    let mut state = setup_channel_info_state("system_user", "O");
    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);

    let effects = reduce(&mut state, Action::Key(alt(KeyCode::Char('3'))));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(p))
            if p.query == "in:general" && p.page == 0
    )));
    let req_all = find_files_request_id(&effects);
    let file = make_test_file("f1", "spec.pdf", "pdf", "application/pdf", None);
    deliver_files_page(&mut state, req_all, 0, vec![file], false);

    // Switching away and back does not re-fetch once loaded.
    let _ = reduce(&mut state, Action::Key(alt(KeyCode::Char('1'))));
    assert_eq!(
        reduce(&mut state, Action::Key(alt(KeyCode::Char('3')))).len(),
        0
    );

    // Alt+Right switches filter to Documents and reloads page 0 with ext: clause.
    let filter_effects = reduce(&mut state, Action::Key(alt(KeyCode::Right)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.files.filter == FileTypeFilter::Documents && m.files.loading
    ));
    assert!(filter_effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(p))
            if p.query.starts_with("in:general ext:") && p.page == 0
    )));

    // Alt+Left cycles back to All and reloads in:general.
    let prev_effects = reduce(&mut state, Action::Key(alt(KeyCode::Left)));
    assert!(prev_effects.iter().any(|e| matches!(
        e,
        Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(p))
            if p.query == "in:general" && p.page == 0
    )));
}

#[test]
fn files_tab_pagination_merge_and_near_bottom_prefetch() {
    let mut state = setup_channel_info_state("system_user", "O");
    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);

    let req0 = find_files_request_id(&reduce(&mut state, Action::Key(alt(KeyCode::Char('3')))));
    let page0: Vec<FileInfo> = (0..usize::from(SEARCH_PAGE_SIZE))
        .map(|i| {
            make_test_file(
                &format!("f{i}"),
                &format!("f{i}.txt"),
                "txt",
                "text/plain",
                None,
            )
        })
        .collect();
    deliver_files_page(&mut state, req0, 0, page0, false);
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m)
            if m.files.has_more && m.files.results.len() == usize::from(SEARCH_PAGE_SIZE)
    ));

    let req1 = (0..4)
        .find_map(|_| {
            reduce(&mut state, Action::Key(key(KeyCode::PageDown)))
                .into_iter()
                .find_map(|e| match e {
                    Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(p)) if p.page == 1 => {
                        Some(p.request_id)
                    }
                    _ => None,
                })
        })
        .unwrap_or_else(|| unreachable!("expected near-bottom page 1 prefetch"));

    let page1 = vec![
        make_test_file("f19", "f19.txt", "txt", "text/plain", None),
        make_test_file("f20", "f20.txt", "txt", "text/plain", None),
        make_test_file("f21", "f21.txt", "txt", "text/plain", None),
    ];
    deliver_files_page(&mut state, req1, 1, page1, true);
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m)
            if !m.files.has_more
                && !m.files.loading_more
                && m.files.has_limitation
                && m.files.results.len() == usize::from(SEARCH_PAGE_SIZE) + 2
    ));
}

#[test]
fn files_tab_rejects_stale_success_and_failure_without_toast() {
    let mut state = setup_channel_info_state("system_user", "O");
    let origin = ChannelInfoOrigin {
        generation: state.workspace_generation,
        channel_id: Uuid::from_u128(10),
    };
    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);

    let req1 = find_files_request_id(&reduce(&mut state, Action::Key(alt(KeyCode::Char('3')))));
    let req2 = find_files_request_id(&reduce(&mut state, Action::Key(alt(KeyCode::Right))));
    assert_ne!(req1, req2);

    deliver_files_page(
        &mut state,
        req1,
        0,
        vec![make_test_file("s", "s.pdf", "pdf", "application/pdf", None)],
        false,
    );
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::Failed {
            origin,
            kind: ChannelInfoFailureKind::FilesPage { request_id: req1 },
            message: "stale".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.files.results.is_empty() && m.files.loading && m.files.error.is_none()
    ));

    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::Failed {
            origin,
            kind: ChannelInfoFailureKind::FilesPage { request_id: req2 },
            message: "network error".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if !m.files.loading && m.files.error.as_deref() == Some("network error")
    ));
}

#[test]
fn files_tab_load_more_failure_surfaces_toast_and_clears_loading() {
    let mut state = setup_channel_info_state("system_user", "O");
    let origin = ChannelInfoOrigin {
        generation: state.workspace_generation,
        channel_id: Uuid::from_u128(10),
    };
    open_with_snapshot(&mut state, ChannelInfoTab::Files, false);
    if let Overlay::ChannelInfo(m) = &mut state.overlay {
        m.files.results = vec![make_test_file("f1", "a.png", "png", "image/png", None)];
        m.files.loading = false;
        m.files.loading_more = true;
        m.files.has_more = true;
        m.files.request_id = 777;
    }
    let _ = reduce(
        &mut state,
        Action::ChannelInfo(ChannelInfoAction::Failed {
            origin,
            kind: ChannelInfoFailureKind::FilesPage { request_id: 777 },
            message: "page 2 failed".to_owned(),
        }),
    );
    assert!(state.banner.is_some());
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if !m.files.loading_more && !m.files.has_more
    ));
}

#[test]
fn files_tab_actions_preview_open_save_and_jump_to_post() {
    let mut state = setup_channel_info_state("system_user", "O");
    let post_id = Uuid::from_u128(555);
    let file = make_test_file("img-1", "diagram.png", "png", "image/png", Some(post_id));

    let load_tab = |s: &mut AppState| {
        open_with_snapshot(s, ChannelInfoTab::Info, false);
        let req = find_files_request_id(&reduce(s, Action::Key(alt(KeyCode::Char('3')))));
        deliver_files_page(s, req, 0, vec![file.clone()], false);
    };

    load_tab(&mut state);
    let preview = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    assert!(
        preview
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadPreview { .. })))
    );

    state.dismiss_overlay();
    load_tab(&mut state);
    let open = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('o'), Modifiers::CONTROL)),
    );
    assert!(open.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::DownloadAttachment(p)) if p.file_id == "img-1" && p.open_after
    )));

    let save = reduce(&mut state, Action::Key(key(KeyCode::Char('s'))));
    assert!(save.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::DownloadAttachment(p)) if p.file_id == "img-1" && !p.open_after
    )));

    let jump = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('g'), Modifiers::CONTROL)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(jump.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPostForJump { post_id: pid, .. }) if *pid == post_id
    )));
}

#[test]
fn preview_mode_info_tab_guards_membership_quick_actions_and_allows_copy_link()
-> Result<(), std::convert::Infallible> {
    let (mut state, preview_id) = setup_preview_channel_info_state();
    assert!(state.is_unjoined_preview_channel(preview_id));
    assert_eq!(state.active_channel().map(|ch| ch.id), Some(preview_id));

    open_with_snapshot(&mut state, ChannelInfoTab::Info, false);

    // Navigation wraps within the single visible Copy Link action.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.info_selected == 0
    ));

    // Enter invokes Copy Link, not Favorite/Mute/Notifications.
    let copy_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(copy_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: CopyKind::ChannelPermalink,
        }) if text == "https://acme.kchat.infomaniak.com/acme/channels/announcements"
    )));

    // Render and verify mouse click on row 0 copies link while clicking below is a no-op.
    let _ = render_app_to_string(&state, 120, 36)?;
    let list_rect = state.layout.get().overlay_list;
    assert_eq!(list_rect.height, 1);

    let click = |column, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: Modifiers::NONE,
        })
    };
    let row0_effects = reduce(&mut state, click(list_rect.x + 2, list_rect.y));
    assert!(row0_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::CopyToClipboard {
            kind: CopyKind::ChannelPermalink,
            ..
        })
    )));
    let below_effects = reduce(&mut state, click(list_rect.x + 2, list_rect.y + 1));
    assert_eq!(below_effects, Vec::new());

    // Even if info_selected were out of range, Enter cannot invoke hidden membership actions.
    if let Overlay::ChannelInfo(m) = &mut state.overlay {
        m.info_selected = 1;
    }
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Enter))),
        Vec::new()
    );
    assert!(matches!(state.overlay, Overlay::ChannelInfo(_)));
    Ok(())
}

#[test]
fn preview_mode_members_tab_blocks_add_role_and_remove_actions() {
    let (mut state, _) = setup_preview_channel_info_state();
    open_with_snapshot(&mut state, ChannelInfoTab::Members, false);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.members_selected = 2;
    }

    for ev in [
        key(KeyCode::Char('a')),
        KeyEvent::new(KeyCode::Char('+'), Modifiers::SHIFT),
        key(KeyCode::Char('r')),
        key(KeyCode::Char('d')),
        key(KeyCode::Delete),
    ] {
        state.clear_banner();
        let effects = reduce(&mut state, Action::Key(ev));
        assert_eq!(effects, Vec::new(), "expected no effects for {ev:?}");
        assert!(
            state.banner.is_some(),
            "expected read-only preview notice for {ev:?}"
        );
        assert!(matches!(
            &state.overlay,
            Overlay::ChannelInfo(m)
                if m.add_member.is_none() && m.pending_confirm.is_none() && !m.mutating
        ));
    }
}

#[test]
fn custom_global_dismiss_backs_out_and_closes_channel_info_layers() {
    let (mut state, _, _) = open_members_ready();
    let custom_file = kerm_tui::KeymapFile::parse_toml("[common.global]\ndismiss = [\"Ctrl+Q\"]\n");
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &custom_file);
    let dismiss = KeyEvent::new(KeyCode::Char('q'), Modifiers::CONTROL);

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.pending_confirm = Some(ChannelInfoConfirm::RemoveMember {
            user_id: Uuid::from_u128(99),
            label: "bob".to_owned(),
        });
        modal.add_member = Some(crate::state::AddMemberPickerState::open(1));
        modal.filter_focused = true;
        modal.filter_query = "bo".to_owned();
    }

    // 1. Clears pending_confirm first.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.pending_confirm.is_none() && m.add_member.is_some()
    ));

    // 2. Exits add_member sub-mode next.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.add_member.is_none() && m.filter_focused
    ));

    // 3. Unfocuses and clears active filter input.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if !m.filter_focused && m.filter_query.is_empty()
    ));

    // 4. Clears unfocused non-empty filter query before closing.
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.filter_query = "al".to_owned();
    }
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.filter_query.is_empty()
    ));

    // 5. Closes ChannelInfo overlay.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn pending_confirm_respects_common_nav_cancel_when_global_dismiss_unbound() {
    let (mut state, _, _) = open_members_ready();
    let file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = [\"q\"]\n",
    );
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &file);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.pending_confirm = Some(ChannelInfoConfirm::RemoveMember {
            user_id: Uuid::from_u128(99),
            label: "bob".to_owned(),
        });
    }

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('q'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.pending_confirm.is_none()
    ));
}

#[test]
fn channel_info_tabs_and_inline_confirm_respect_custom_common_bindings() {
    let (mut state, _, _) = open_members_ready();
    let file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\nfocus_next = [\"F6\"]\nfocus_prev = [\"F7\"]\n\
         [common.modal]\nconfirm_yes = [\"k\"]\nconfirm_no = [\"x\"]\n",
    );
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &file);

    // Custom focus_next cycles Members -> Files -> Info.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(6))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Files
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(7))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.active_tab == ChannelInfoTab::Members
    ));

    // Custom `[common.modal] confirm_no` cancels pending_confirm; unbound `n` does not.
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.pending_confirm = Some(ChannelInfoConfirm::RemoveMember {
            user_id: Uuid::from_u128(99),
            label: "bob".to_owned(),
        });
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.pending_confirm.is_some()
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('x'))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m) if m.pending_confirm.is_none()
    ));
}

#[test]
fn channel_info_members_tab_aborted_vim_chord_does_not_trigger_role_toggle() {
    let (mut state, _, _) = open_members_ready();
    state.keymap = ChatKeymap::load(
        KeymapPreset::Vim,
        &kerm_tui::KeymapFile::parse_toml("[common.nav]\nmove_down = \"g j\"\n"),
    );

    // `g` starts a pending handled `[common.nav]` chord (`g j`).
    let fx_g = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(fx_g, Vec::new());
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));

    // Following with `r` aborts the pending chord without emitting `SetChannelMemberAdmin`.
    let fx_r = reduce(&mut state, Action::Key(key(KeyCode::Char('r'))));
    assert_eq!(fx_r, Vec::new());
    assert_eq!(state.keymap.pending_prefix(), None);
}
