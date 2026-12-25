//! Unit tests for multi-select GM picker, GM search, and GM creation reducer flows.

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::model::MAX_GM_PEERS;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::{
    Action, DmAction, DraftClearPolicy, Effect, PostEffect, QueryEffect,
    dm_tests::{key, make_channel, make_user, setup_state as base_setup_state},
    params::{CreateDirectChannelParams, CreateGroupChannelParams, SearchGroupChannelsParams},
    reduce,
};
use crate::state::{AppState, DmPickerState, Overlay};

fn setup_gm_state() -> (AppState, Uuid) {
    let (mut state, me_id, _dm_alice) = base_setup_state();
    state.users.clear();
    state.insert_users([
        make_user(me_id.as_u128(), "me", None, 0),
        make_user(11, "u1", None, 0),
        make_user(12, "u2", None, 0),
        make_user(13, "u3", None, 0),
        make_user(14, "u4", None, 0),
        make_user(15, "u5", None, 0),
        make_user(16, "u6", None, 0),
        make_user(17, "u7", None, 0),
        make_user(18, "u8", None, 0),
    ]);
    state.rebuild_sidebar();
    (state, me_id)
}

fn open_picker(state: &mut AppState, pending_message: Option<String>) {
    let req_id = state.next_dm_search_request_id();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        request_id: req_id,
        pending_message,
        ..DmPickerState::default()
    })));
}

fn type_query(state: &mut AppState, text: &str) {
    for ch in text.chars() {
        reduce(state, key(KeyCode::Char(ch)));
    }
}

#[test]
fn tab_toggles_up_to_seven_peers_enforces_limit_and_rejects_self() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _me_id) = setup_gm_state();
    open_picker(&mut state, None);

    // Highlight "me" -> Tab sets self_not_allowed notice.
    type_query(&mut state, "me");
    reduce(&mut state, key(KeyCode::Tab));
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.selected_peers.is_empty()
                && p.limit_notice
                    .as_deref()
                    .is_some_and(|n| n.contains("already included"))
    ));
    reduce(&mut state, key(KeyCode::Backspace));
    reduce(&mut state, key(KeyCode::Backspace));

    // Select u1..u7 via Tab.
    for i in 1..=MAX_GM_PEERS {
        type_query(&mut state, &format!("u{i}"));
        reduce(&mut state, key(KeyCode::Tab));
        assert!(matches!(
            state.overlay,
            Overlay::DmPicker(ref p)
                if p.selected_peers.len() == i && p.query.is_empty() && p.limit_notice.is_none()
        ));
    }

    // 8th peer hits MAX_GM_PEERS limit and shows inline notice.
    type_query(&mut state, "u8");
    reduce(&mut state, key(KeyCode::Tab));
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.selected_peers.len() == MAX_GM_PEERS
                && p.limit_notice.as_deref().is_some_and(|n| n.contains('7'))
    ));
}

#[test]
fn backspace_on_empty_query_pops_last_selected_peer() {
    let (mut state, _me_id) = setup_gm_state();
    open_picker(&mut state, None);
    if let Overlay::DmPicker(picker) = &mut state.overlay {
        picker.selected_peers = vec![Uuid::from_u128(11), Uuid::from_u128(12)];
        picker.limit_notice = Some("limit".to_owned());
    }

    reduce(&mut state, key(KeyCode::Backspace));
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.selected_peers == vec![Uuid::from_u128(11)] && p.limit_notice.is_none()
    ));
}

#[test]
fn enter_with_zero_peers_opens_and_auto_unhides_existing_gm() {
    let (mut state, _me_id) = setup_gm_state();
    let hidden_gm_id = Uuid::from_u128(200);
    state.channels.push(make_channel(
        hidden_gm_id.as_u128(),
        ChannelType::Group,
        "gm-hidden",
        "ops-triage",
    ));
    state
        .hidden_conversations
        .hidden_group_channels
        .insert(hidden_gm_id);
    state.rebuild_sidebar();

    open_picker(&mut state, Some("hello gm".to_owned()));
    type_query(&mut state, "ops-triage");
    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.active_channel_id, Some(hidden_gm_id));
    assert!(
        !state
            .hidden_conversations
            .hidden_group_channels
            .contains(&hidden_gm_id)
    );
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SetConversationVisibility(p))
            if p.channel_id == hidden_gm_id && p.visible
    )));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            channel_id,
            message,
            draft_policy: DraftClearPolicy::Keep,
            ..
        }) if *channel_id == hidden_gm_id && message == "hello gm"
    )));
}

#[test]
fn enter_with_one_or_many_peers_routes_to_direct_or_group_creation() {
    let (mut state, me_id) = setup_gm_state();

    // 1 peer selected: Enter creates/opens 1:1 DM.
    open_picker(&mut state, None);
    if let Overlay::DmPicker(picker) = &mut state.overlay {
        picker.selected_peers = vec![Uuid::from_u128(12)];
    }
    let dm_effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        dm_effects.as_slice(),
        [Effect::Query(QueryEffect::CreateDirectChannel(
            CreateDirectChannelParams {
                my_user_id,
                target_user_id,
                ..
            }
        ))] if *my_user_id == me_id && *target_user_id == Uuid::from_u128(12)
    ));

    // 2 peers selected: Enter emits CreateGroupChannel with [me, p1, p2] and pending_message.
    open_picker(&mut state, Some("kickoff".to_owned()));
    if let Overlay::DmPicker(picker) = &mut state.overlay {
        picker.selected_peers = vec![Uuid::from_u128(11), Uuid::from_u128(12)];
    }
    let gm_effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        gm_effects.as_slice(),
        [Effect::Query(QueryEffect::CreateGroupChannel(
            CreateGroupChannelParams {
                user_ids,
                pending_message: Some(msg),
                ..
            }
        ))] if user_ids == &vec![me_id, Uuid::from_u128(11), Uuid::from_u128(12)]
            && msg == "kickoff"
    ));
}

#[test]
fn group_channels_searched_fences_stale_requests_and_populates_fresh() {
    let (mut state, _me_id) = setup_gm_state();
    open_picker(&mut state, None);

    let effects = reduce(&mut state, key(KeyCode::Char('a')));
    let req_id = match &state.overlay {
        Overlay::DmPicker(p) => {
            assert!(p.group_loading);
            p.request_id
        }
        other => unreachable!("expected DmPicker, got {other:?}"),
    };
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchGroupChannels(SearchGroupChannelsParams {
            request_id,
            term,
            ..
        })) if *request_id == req_id && term == "a"
    )));

    let gm_stale = make_channel(301, ChannelType::Group, "gm-stale", "stale");
    let gm_fresh = make_channel(302, ChannelType::Group, "gm-fresh", "alpha");
    let generation = state.workspace_generation;

    for (g, r) in [
        (generation + 1, req_id),
        (generation, req_id.wrapping_sub(1)),
    ] {
        reduce(
            &mut state,
            Action::Dm(DmAction::GroupChannelsSearched {
                generation: g,
                request_id: r,
                channels: vec![gm_stale.clone()],
            }),
        );
    }
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p) if p.group_results.is_empty() && p.group_loading
    ));

    reduce(
        &mut state,
        Action::Dm(DmAction::GroupChannelsSearched {
            generation,
            request_id: req_id,
            channels: vec![gm_fresh],
        }),
    );
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p) if p.group_results.len() == 1 && !p.group_loading
    ));
}

#[test]
fn group_channel_created_ensures_entry_opens_sends_pending_and_refreshes() {
    let (mut state, _me_id) = setup_gm_state();
    let gm = make_channel(302, ChannelType::Group, "gm-fresh", "alpha");
    let generation = state.workspace_generation;

    let effects = reduce(
        &mut state,
        Action::Dm(DmAction::GroupChannelCreated {
            generation,
            channel: Box::new(gm.clone()),
            pending_message: Some("welcome".to_owned()),
        }),
    );
    assert_eq!(state.active_channel_id, Some(gm.id));
    assert!(state.channels.iter().any(|ch| ch.id == gm.id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            channel_id,
            message,
            draft_policy: DraftClearPolicy::Keep,
            ..
        }) if *channel_id == gm.id && message == "welcome"
    )));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
}

#[test]
fn mouse_click_on_dm_picker_row_toggles_user_when_peers_selected() {
    let (mut state, _me_id) = setup_gm_state();
    let alice_id = Uuid::from_u128(11);
    let bob_id = Uuid::from_u128(12);
    open_picker(&mut state, None);
    if let Overlay::DmPicker(picker) = &mut state.overlay {
        picker.selected_peers = vec![alice_id];
    }

    // Locate bob's rendered row index in dm_picker_items.
    let bob_row = match &state.overlay {
        Overlay::DmPicker(picker) => state
            .dm_picker_items(picker)
            .iter()
            .position(
                |item| matches!(item, crate::state::DmPickerItem::User(c) if c.user.id == bob_id),
            )
            .unwrap_or_else(|| unreachable!("bob must appear in picker")),
        other => unreachable!("expected DmPicker, got {other:?}"),
    };
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(0, 0, 62, 20);
    regions.overlay_list = Rect::new(1, 3, 60, 14);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    let click_y = 3 + u16::try_from(bob_row).unwrap_or_else(|e| unreachable!("{e}"));
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: click_y,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p) if p.selected_peers == vec![alice_id, bob_id]
    ));
}

#[test]
fn tab_adding_peer_with_active_query_fences_inflight_user_and_group_searches() {
    let (mut state, _me_id) = setup_gm_state();
    open_picker(&mut state, None);

    // Type query to trigger in-flight SearchUsers + SearchGroupChannels with pre_tab_req_id.
    type_query(&mut state, "u1");
    let pre_tab_req_id = match &state.overlay {
        Overlay::DmPicker(p) => p.request_id,
        other => unreachable!("expected DmPicker, got {other:?}"),
    };

    // Press Tab to select u1 (clears query and fences pre_tab_req_id), then move selection to 2.
    reduce(&mut state, key(KeyCode::Tab));
    reduce(&mut state, key(KeyCode::Down));
    reduce(&mut state, key(KeyCode::Down));

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Dm(DmAction::UsersSearched {
            generation,
            request_id: pre_tab_req_id,
            query: "u1".to_owned(),
            users: vec![make_user(99, "stale_user", None, 0)],
            direct_command: false,
            pending_message: None,
        }),
    );
    reduce(
        &mut state,
        Action::Dm(DmAction::GroupChannelsSearched {
            generation,
            request_id: pre_tab_req_id,
            channels: vec![make_channel(400, ChannelType::Group, "gm-stale", "stale")],
        }),
    );

    assert!(matches!(
        state.overlay,
        Overlay::DmPicker(ref p)
            if p.selected == 2 && p.group_results.is_empty() && !p.loading && !p.group_loading
    ));
}
