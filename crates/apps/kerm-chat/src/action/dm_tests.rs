//! Unit tests for `/msg` DM creation, user search, `DmPicker`, and `Ctrl+K` New DM entries.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    server::Server,
    user::{CurrentUser, User},
};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use super::{
    Action, DmAction, DraftClearPolicy, Effect, PostEffect, QueryEffect,
    params::{CreateDirectChannelParams, SearchUsersParams},
    reduce,
};
use crate::state::{AppState, BannerKind, DmPickerState, FocusPane, Overlay, QuickSwitcherState};

pub(super) fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_and_enter(state: &mut AppState, text: &str) -> Vec<Effect> {
    for ch in text.chars() {
        reduce(state, key(KeyCode::Char(ch)));
    }
    reduce(state, key(KeyCode::Enter))
}

pub(super) fn make_user(id: u128, username: &str, nick: Option<&str>, delete_at: u64) -> User {
    User {
        id: Uuid::from_u128(id),
        user_id: None,
        username: username.to_owned(),
        first_name: None,
        last_name: None,
        nickname: nick.map(str::to_owned),
        is_bot: false,
        delete_at,
        public_picture_url: None,
    }
}

pub(super) fn make_channel(id: u128, kind: ChannelType, name: &str, display_name: &str) -> Channel {
    Channel {
        id: Uuid::from_u128(id),
        team_id: Some(Uuid::from_u128(1)),
        kind,
        display_name: display_name.to_owned(),
        name: name.to_owned(),
        header: None,
        purpose: None,
        last_post_at: 0,
        last_root_post_at: 0,
        total_msg_count: 0,
        total_msg_count_root: 0,
        creator_id: None,
        delete_at: 0,
    }
}

pub(super) fn setup_state() -> (AppState, Uuid, Uuid) {
    let mut state = AppState::new(ThemePreset::Charm);
    let team_id = Uuid::from_u128(1);
    let me_id = Uuid::from_u128(10);
    let alice_id = Uuid::from_u128(11);
    let dm_alice_id = Uuid::from_u128(100);
    let general_id = Uuid::from_u128(101);

    state.servers = vec![
        serde_json::from_value::<Server>(serde_json::json!({
            "id": team_id,
            "name": "acme",
            "display_name": "Acme"
        }))
        .unwrap_or_else(|e| unreachable!("{e}")),
    ];
    state.me = Some(
        serde_json::from_value::<CurrentUser>(serde_json::json!({
            "id": me_id,
            "user_id": 1,
            "username": "me"
        }))
        .unwrap_or_else(|e| unreachable!("{e}")),
    );
    state.channels = vec![
        make_channel(
            general_id.as_u128(),
            ChannelType::Public,
            "general",
            "General",
        ),
        make_channel(
            dm_alice_id.as_u128(),
            ChannelType::Direct,
            &format!("{me_id}__{alice_id}"),
            "",
        ),
    ];
    state.insert_users([make_user(alice_id.as_u128(), "alice", Some("Alice"), 0)]);
    state.active_channel_id = Some(general_id);
    state.rebuild_sidebar();
    (state, me_id, dm_alice_id)
}

fn expect_search_req_id(effects: &[Effect], expected_term: &str, expected_direct: bool) -> u64 {
    let Some((request_id, term, direct_command)) = effects.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::SearchUsers(SearchUsersParams {
            request_id,
            term,
            direct_command,
            ..
        })) => Some((*request_id, term.as_str(), *direct_command)),
        _ => None,
    }) else {
        unreachable!("expected SearchUsers effect, got {effects:?}");
    };
    assert_eq!(term, expected_term);
    assert_eq!(direct_command, expected_direct);
    request_id
}

#[test]
fn slash_msg_without_args_opens_dm_picker_and_fences_stale_responses() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let effects = type_and_enter(&mut state, "/msg");
    assert!(matches!(state.overlay, Overlay::DmPicker(ref p) if p.loading && p.query.is_empty()));
    let Some(r1) = effects.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::ListTeamUsers { request_id, .. }) => Some(*request_id),
        _ => None,
    }) else {
        unreachable!("expected ListTeamUsers effect, got {effects:?}");
    };

    let search = reduce(&mut state, key(KeyCode::Char('b')));
    let r2 = expect_search_req_id(&search, "b", false);
    assert!(r2 > r1);

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Dm(DmAction::TeamUsersLoaded {
            generation,
            request_id: r1,
            users: vec![make_user(13, "carol", Some("Carol"), 0)],
        }),
    );
    assert!(matches!(state.overlay, Overlay::DmPicker(ref p) if p.loading));

    reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: r2,
            query: "b".to_owned(),
            users: vec![make_user(12, "bob", Some("Bob"), 0)],
            direct_command: false,
            pending_message: None,
        }),
    );
    let confirm = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &confirm[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            target_user_id,
            pending_message: None,
            ..
        }))] if *target_user_id == Uuid::from_u128(12)
    ));
}

#[test]
fn slash_msg_with_existing_dm_or_cached_user_opens_or_creates_immediately() {
    let (mut state, me_id, dm_alice) = setup_state();
    let bob_id = Uuid::from_u128(12);
    state.insert_users([make_user(bob_id.as_u128(), "bob", Some("Bob"), 0)]);

    let effects = type_and_enter(&mut state, "/msg @alice hello");
    assert_eq!(state.active_channel_id, Some(dm_alice));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            channel_id,
            message,
            draft_policy: DraftClearPolicy::Keep,
            ..
        }) if *channel_id == dm_alice && message == "hello"
    )));

    let effects = type_and_enter(&mut state, "/msg bob hi there");
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            my_user_id,
            target_user_id,
            pending_message: Some(msg),
            ..
        }))] if *my_user_id == me_id && *target_user_id == bob_id && msg == "hi there"
    ));
}

#[test]
fn slash_msg_unknown_user_searches_server_and_disambiguates_multiple_matches() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let effects = type_and_enter(&mut state, "/msg @charlie ping");
    let req_id = expect_search_req_id(&effects, "charlie", true);

    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: req_id,
            query: "charlie".to_owned(),
            users: vec![
                make_user(21, "charlie_a", Some("Charlie A"), 0),
                make_user(22, "charlie_b", Some("Charlie B"), 0),
            ],
            direct_command: true,
            pending_message: Some("ping".to_owned()),
        }),
    );
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.query == "charlie"
                && p.results.len() == 2
                && p.pending_message.as_deref() == Some("ping")
    ));
}

#[test]
fn slash_msg_direct_search_empty_after_filtering_deleted_shows_error() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let generation = state.workspace_generation;
    let req_id = state.next_dm_search_request_id();
    reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: req_id,
            query: "ghost".to_owned(),
            users: vec![make_user(23, "ghost", None, 1_700_000_000_000)],
            direct_command: true,
            pending_message: None,
        }),
    );
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));
}

#[test]
fn slash_msg_and_quick_switcher_support_self_dm() {
    let (mut state, me_id, _dm_alice) = setup_state();
    state.insert_users([make_user(me_id.as_u128(), "me", Some("My Name"), 0)]);

    let effects = type_and_enter(&mut state, "/msg me personal note");
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            my_user_id,
            target_user_id,
            pending_message: Some(msg),
            ..
        }))] if *my_user_id == me_id && *target_user_id == me_id && msg == "personal note"
    ));

    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "me".to_owned(),
        ..QuickSwitcherState::default()
    }));
    let sw_effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        &sw_effects[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            my_user_id,
            target_user_id,
            ..
        }))] if *my_user_id == me_id && *target_user_id == me_id
    ));

    let generation = state.workspace_generation;
    let req_id = state.next_dm_search_request_id();
    let search_fx = reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: req_id,
            query: "me".to_owned(),
            users: vec![make_user(me_id.as_u128(), "me", Some("My Name"), 0)],
            direct_command: true,
            pending_message: None,
        }),
    );
    assert!(matches!(
        &search_fx[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            my_user_id,
            target_user_id,
            ..
        }))] if *my_user_id == me_id && *target_user_id == me_id
    ));
}

fn setup_deactivated_dm() -> (AppState, Uuid, Uuid) {
    let (mut state, me_id, _dm_alice) = setup_state();
    let bob_id = Uuid::from_u128(77);
    let dm_bob_id = Uuid::from_u128(177);
    state.channels.push(make_channel(
        dm_bob_id.as_u128(),
        ChannelType::Direct,
        &format!("{me_id}__{bob_id}"),
        "",
    ));
    state.insert_users([make_user(
        bob_id.as_u128(),
        "bob",
        Some("Bob Gone"),
        1_700_000_000_000,
    )]);
    state.rebuild_sidebar();
    (state, bob_id, dm_bob_id)
}

#[test]
fn deactivated_dm_blocks_channel_messages_attachments_and_scheduling() {
    let (mut state, _bob_id, dm_bob_id) = setup_deactivated_dm();

    let msg_fx = type_and_enter(&mut state, "/msg bob hello");
    assert_eq!(state.active_channel_id, Some(dm_bob_id));
    assert!(
        !msg_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { .. })))
    );
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));

    state.clear_banner();
    assert_eq!(type_and_enter(&mut state, "still there?"), Vec::new());
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));
    assert_eq!(state.composer.lines().join("\n"), "still there?");

    state.clear_composer();
    for cmd in ["/me waves", "/attach clipboard", "/schedule +30m hi"] {
        state.clear_banner();
        let fx = type_and_enter(&mut state, cmd);
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::Post(_) | Effect::Media(_))),
            "expected {cmd} to be blocked, got {fx:?}"
        );
        assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));
    }
    state.composer.insert_str("draft");
    state.clear_banner();
    let alt_s = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT)),
    );
    assert_eq!(alt_s, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));

    state.clear_composer();
    let _ = type_and_enter(&mut state, "/help");
    assert_eq!(state.overlay, Overlay::Help);
}

#[test]
fn deactivated_dm_blocks_thread_replies_and_thread_scheduling() {
    let (mut state, bob_id, dm_bob_id) = setup_deactivated_dm();
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501),
        "channel_id": dm_bob_id,
        "user_id": bob_id,
        "message": "last message",
        "create_at": 1_000_u64,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    state.open_thread(dm_bob_id, root);

    state.clear_banner();
    assert_eq!(type_and_enter(&mut state, "thread reply"), Vec::new());
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));

    state.clear_banner();
    let thread_alt_s = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT)),
    );
    assert_eq!(thread_alt_s, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(state.banner, Some(ref b) if b.kind == BannerKind::Error));
}

#[test]
fn direct_channel_created_opens_channel_sends_pending_message_and_refreshes_sidebar() {
    let (mut state, me_id, _dm_alice) = setup_state();
    let bob_id = Uuid::from_u128(12);
    let new_dm_id = Uuid::from_u128(200);
    state.insert_users([make_user(bob_id.as_u128(), "bob", Some("Bob"), 0)]);
    let dm = make_channel(
        new_dm_id.as_u128(),
        ChannelType::Direct,
        &format!("{me_id}__{bob_id}"),
        "",
    );

    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Dm(DmAction::DirectChannelCreated {
            generation,
            channel: Box::new(dm),
            pending_message: Some("first hi".to_owned()),
        }),
    );

    assert_eq!(state.active_channel_id, Some(new_dm_id));
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(state.has_channel_entry(new_dm_id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            channel_id,
            message,
            ..
        }) if *channel_id == new_dm_id && message == "first hi"
    )));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
}

#[test]
fn quick_switcher_lists_cached_users_as_new_dm_and_creates_channel_on_confirm() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let bob_id = Uuid::from_u128(12);
    let deleted_id = Uuid::from_u128(13);
    state.insert_users([
        make_user(bob_id.as_u128(), "bob", Some("Bob"), 0),
        make_user(deleted_id.as_u128(), "bobby_deleted", None, 999),
    ]);

    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "bob".to_owned(),
        ..QuickSwitcherState::default()
    }));
    assert_eq!(state.filtered_switcher_items("bob", &[]).len(), 1);

    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            target_user_id,
            ..
        }))] if *target_user_id == bob_id
    ));
}

#[test]
fn dm_picker_failed_clears_loading_and_mouse_scroll_moves_selection() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let req_id = state.next_dm_search_request_id();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        loading: true,
        request_id: req_id,
        results: vec![
            make_user(12, "bob", Some("Bob"), 0),
            make_user(13, "carol", Some("Carol"), 0),
        ],
        ..DmPickerState::default()
    })));

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Dm(DmAction::Failed(generation, None, "create err".to_owned())),
    );
    assert!(matches!(state.overlay, Overlay::DmPicker(ref p) if p.loading));
    assert!(matches!(state.banner, Some(ref b) if b.text == "create err"));

    reduce(
        &mut state,
        Action::Dm(DmAction::Failed(
            generation,
            Some(req_id),
            "boom".to_owned(),
        )),
    );
    assert!(matches!(state.overlay, Overlay::DmPicker(ref p) if !p.loading));
    assert!(matches!(state.banner, Some(ref b) if b.text == "boom"));

    let scroll = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 10,
        row: 10,
        modifiers: KeyModifiers::NONE,
    };
    reduce(&mut state, Action::Mouse(scroll));
    assert!(matches!(state.overlay, Overlay::DmPicker(ref p) if p.selected == 1));

    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    reduce(&mut state, Action::Mouse(click_outside));
    assert_eq!(state.overlay, Overlay::None);
}

fn assert_has_user_search_for_team(effects: &[Effect], effective_team: Uuid) {
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchUsers(SearchUsersParams { team_id, .. }))
            if *team_id == effective_team
    )));
}

#[test]
fn dm_effects_use_server_effective_team_id_when_different_from_server_id() {
    let (mut state, me_id, _dm_alice) = setup_state();
    let effective_team = Uuid::from_u128(999);
    state.servers = vec![
        serde_json::from_value::<Server>(serde_json::json!({
            "id": Uuid::from_u128(1), "team_id": effective_team, "name": "acme", "display_name": "Acme"
        }))
        .unwrap_or_else(|e| unreachable!("{e}")),
    ];

    assert!(type_and_enter(&mut state, "/msg").iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::ListTeamUsers { team_id, .. }) if *team_id == effective_team
    )));

    let picker_search = reduce(&mut state, key(KeyCode::Char('z')));
    assert_has_user_search_for_team(&picker_search, effective_team);
    assert!(
        picker_search
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::SearchGroupChannels(_))))
    );

    state.dismiss_overlay();
    assert_has_user_search_for_team(
        &type_and_enter(&mut state, "/msg unknown_user"),
        effective_team,
    );

    let dm = make_channel(
        205,
        ChannelType::Direct,
        &format!("{me_id}__{}", Uuid::from_u128(55)),
        "",
    );
    let generation = state.workspace_generation;
    let created_eff = reduce(
        &mut state,
        Action::Dm(DmAction::DirectChannelCreated {
            generation,
            channel: Box::new(dm),
            pending_message: None,
        }),
    );
    assert!(created_eff.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::RefreshChannels { team_id, .. }) if *team_id == effective_team
    )));
}

#[test]
fn superseded_direct_search_and_stale_dm_failed_are_ignored() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    let eff1 = type_and_enter(&mut state, "/msg first_u hello");
    let r1 = expect_search_req_id(&eff1, "first_u", true);
    let eff2 = type_and_enter(&mut state, "/msg second_u");
    let r2 = expect_search_req_id(&eff2, "second_u", true);
    assert!(r2 > r1);

    let generation = state.workspace_generation;
    let stale_ok = reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: r1,
            query: "first_u".to_owned(),
            users: vec![make_user(31, "first_u", None, 0)],
            direct_command: true,
            pending_message: Some("hello".to_owned()),
        }),
    );
    assert_eq!(stale_ok, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.banner, None);

    reduce(
        &mut state,
        Action::Dm(DmAction::Failed(generation, Some(r1), "stale".to_owned())),
    );
    assert_eq!(state.banner, None);

    // Dismissing DmPicker fences late failures from its in-flight search.
    let picker_eff = type_and_enter(&mut state, "/msg");
    let Some(modal_req) = picker_eff.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::ListTeamUsers { request_id, .. }) => Some(*request_id),
        _ => None,
    }) else {
        unreachable!("expected ListTeamUsers");
    };
    reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(state.overlay, Overlay::None);
    reduce(
        &mut state,
        Action::Dm(DmAction::Failed(
            generation,
            Some(modal_req),
            "late modal err".to_owned(),
        )),
    );
    assert_eq!(state.banner, None);
}

#[test]
fn slash_msg_prefers_exact_cached_user_over_fuzzy_existing_dm() {
    let (mut state, me_id, _dm_alice) = setup_state();
    let bob_smith_id = Uuid::from_u128(41);
    let bob_id = Uuid::from_u128(42);
    state.channels.push(make_channel(
        241,
        ChannelType::Direct,
        &format!("{me_id}__{bob_smith_id}"),
        "",
    ));
    state.insert_users([
        make_user(bob_smith_id.as_u128(), "bob_smith", Some("Bob Smith"), 0),
        make_user(bob_id.as_u128(), "bob", Some("Bob"), 0),
    ]);
    state.rebuild_sidebar();

    let effects = type_and_enter(&mut state, "/msg bob hi");
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::CreateDirectChannel(CreateDirectChannelParams {
            target_user_id,
            pending_message: Some(msg),
            ..
        }))] if *target_user_id == bob_id && msg == "hi"
    ));
}

#[test]
fn confirm_dm_picker_is_noop_when_candidates_are_empty() {
    let (mut state, _me_id, _dm_alice) = setup_state();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: "zzz_none".to_owned(),
        loading: true,
        request_id: 5,
        pending_message: Some("keep me".to_owned()),
        ..DmPickerState::default()
    })));

    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.loading && p.pending_message.as_deref() == Some("keep me")
    ));
}
