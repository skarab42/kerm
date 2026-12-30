//! Unit and reducer tests for the contextual sidebar Actions modal (`a`).

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::sidebar::SidebarMenuAction;
use kerm_tui::{
    ChordEventExt, DispatchOutcome, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    action::{Action, Effect, PostEffect, reduce},
    keymap::{ChatKeymap, ChatSidebarAction},
    state::{AppState, FocusPane, LoadStatus, Overlay, SidebarActionsModalState, SidebarRow},
    test_helpers::render_app_to_string,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn mouse_action(kind: MouseEventKind, column: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: Modifiers::NONE,
    })
}

fn populate_sample_channels(state: &mut AppState) -> Result<(), serde_json::Error> {
    for i in 1..=20_u128 {
        let id = Uuid::from_u128(i);
        let ch: Channel = serde_json::from_value(json!({
            "id": id,
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": format!("chan-{i:02}"),
            "name": format!("chan-{i:02}"),
            "total_msg_count": 5,
            "total_msg_count_root": 5,
        }))?;
        let msg_root = if i == 1 || i == 4 { 2 } else { 5 };
        let member: ChannelMember = serde_json::from_value(json!({
            "channel_id": id,
            "user_id": Uuid::from_u128(99),
            "msg_count": msg_root,
            "msg_count_root": msg_root,
            "notify_props": {},
        }))?;
        state.members.insert(id, member);
        state.channels.push(ch);
    }
    Ok(())
}

fn setup_state() -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Sidebar;
    state.show_unread_section = true;
    state.servers = vec![serde_json::from_value::<Server>(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme",
        "team_id": Uuid::from_u128(100),
    }))?];
    state.me = Some(serde_json::from_value::<CurrentUser>(json!({
        "id": Uuid::from_u128(99), "user_id": 99, "username": "alice",
    }))?);
    populate_sample_channels(&mut state)?;

    let regular_ids: Vec<Uuid> = state.channels[4..].iter().map(|c| c.id).collect();
    let categories: Vec<ChannelCategory> = serde_json::from_value(json!([
        {"id": "fav-1", "type": "favorites", "display_name": "Favorites", "channel_ids": [Uuid::from_u128(2)], "muted": false},
        {"id": "cat-ops", "type": "custom", "display_name": "Ops", "channel_ids": [Uuid::from_u128(4)], "muted": false},
        {"id": "ch-1", "type": "channels", "display_name": "Channels", "channel_ids": regular_ids, "muted": false}
    ]))?;
    state.categories = categories;
    state.category_order = vec!["fav-1".to_owned(), "cat-ops".to_owned(), "ch-1".to_owned()];
    let _ = state.drafts.upsert_local_at(
        (Uuid::from_u128(4), None),
        "wip".to_owned(),
        None,
        1_700_000_000_000,
    );
    state.rebuild_sidebar();
    Ok(state)
}

fn find_row(state: &AppState, pred: impl Fn(&SidebarRow) -> bool) -> usize {
    state
        .sidebar_rows
        .iter()
        .position(pred)
        .unwrap_or_else(|| unreachable!("expected sidebar row in fixture"))
}

fn open_actions_on(
    state: &mut AppState,
    pred: impl Fn(&SidebarRow) -> bool,
) -> Result<&SidebarActionsModalState, String> {
    state.selected_row = find_row(state, pred);
    let _ = reduce(state, Action::Key(key(KeyCode::Char('a'))));
    match &state.overlay {
        Overlay::SidebarActions(modal) => Ok(modal),
        other => Err(format!("expected SidebarActions modal, got {other:?}")),
    }
}

#[test]
fn open_actions_is_bound_to_a_across_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.sidebar, key(KeyCode::Char('a'))),
            DispatchOutcome::Matched(ChatSidebarAction::OpenActions)
        );
        assert_eq!(
            km.sidebar
                .primary_key(ChatSidebarAction::OpenActions)
                .as_deref(),
            Some("a")
        );
    }
}

#[test]
fn open_actions_opens_contextual_modal_for_channel_and_custom_category()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;

    let modal = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(4)),
    )?;
    assert_eq!(modal.target_label, "chan-04");
    assert_eq!(modal.selected, 0);
    assert_eq!(modal.actions[0], SidebarMenuAction::MoveChannel);
    assert!(modal.actions.contains(&SidebarMenuAction::ToggleFavorite {
        currently_favorited: false,
    }));
    assert!(
        modal
            .actions
            .contains(&SidebarMenuAction::ChannelNotifications)
    );
    state.dismiss_overlay();

    let modal = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Header(h) if h.id == "cat:cat-ops"),
    )?;
    assert_eq!(modal.target_label, "Ops");
    assert!(modal.actions.contains(&SidebarMenuAction::RenameCategory));
    assert!(modal.actions.contains(&SidebarMenuAction::DeleteCategory));
    assert!(modal.actions.contains(&SidebarMenuAction::MoveReorder));
    Ok(())
}

#[test]
fn open_actions_opens_contextual_modal_for_standard_and_virtual_sections()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;

    let modal = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Header(h) if h.id == "channels"),
    )?;
    assert_eq!(modal.target_label, "Channels");
    assert!(!modal.actions.contains(&SidebarMenuAction::RenameCategory));
    assert!(modal.actions.contains(&SidebarMenuAction::SortCategory));
    assert!(modal.actions.contains(&SidebarMenuAction::MarkCategoryRead));
    state.dismiss_overlay();

    let modal = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Header(h) if h.id == "unreads"),
    )?;
    assert_eq!(modal.target_label, "UNREADS");
    assert_eq!(
        modal.actions,
        vec![
            SidebarMenuAction::MarkCategoryRead,
            SidebarMenuAction::BrowseChannels,
            SidebarMenuAction::CreateChannel,
            SidebarMenuAction::CreateCategory,
            SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: true,
            },
        ]
    );
    Ok(())
}

#[test]
fn open_actions_is_noop_on_threads_drafts_show_more_and_empty_sidebar()
-> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;

    for row in [
        find_row(&state, |r| matches!(r, SidebarRow::ThreadsView)),
        find_row(&state, |r| matches!(r, SidebarRow::DraftsView)),
        find_row(&state, |r| matches!(r, SidebarRow::ShowMore { .. })),
    ] {
        state.selected_row = row;
        let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
        assert_eq!(effects, []);
        assert_eq!(state.overlay, Overlay::None);
    }

    state.sidebar_rows.clear();
    state.selected_row = 0;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn sidebar_actions_navigation_home_end_and_esc_dismiss() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state.apply_keymap(KeymapPreset::Vim);
    let len = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(4)),
    )?
    .actions
    .len();
    assert!(len >= 5);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 2));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('k'))));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::End)));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == len - 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Home)));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 0));
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('G'), Modifiers::SHIFT)),
    );
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == len - 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == len - 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 0));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Up)));
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == len - 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn sidebar_actions_confirm_dispatches_channel_handlers() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let chan_pred =
        |r: &SidebarRow| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(4));

    let _ = open_actions_on(&mut state, chan_pred)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::MoveChannel(_)));
    state.dismiss_overlay();

    let _ = open_actions_on(&mut state, chan_pred)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::UpdateCategories(_))))
    );

    let _ = open_actions_on(&mut state, chan_pred)?;
    for _ in 0..3 {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::ChannelNotify(_)));
    Ok(())
}

#[test]
fn sidebar_actions_confirm_dispatches_category_and_virtual_handlers()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let custom_pred = |r: &SidebarRow| matches!(r, SidebarRow::Header(h) if h.id == "cat:cat-ops");

    let _ = open_actions_on(&mut state, custom_pred)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::CategoryInput(_)));
    state.dismiss_overlay();

    let _ = open_actions_on(&mut state, custom_pred)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::CategorySort(_)));
    state.dismiss_overlay();

    let _ = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Header(h) if h.id == "unreads"),
    )?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::End)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SetShowUnreadSection(_))))
    );
    Ok(())
}

#[test]
fn sidebar_actions_mouse_scroll_click_and_outside_dismiss() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let _ = open_actions_on(
        &mut state,
        |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(4)),
    )?;
    let _ = render_app_to_string(&state, 80, 24)?;

    let list_rect = state.layout.get().overlay_list;
    let _ = reduce(
        &mut state,
        mouse_action(MouseEventKind::ScrollDown, list_rect.x, list_rect.y),
    );
    assert!(matches!(&state.overlay, Overlay::SidebarActions(m) if m.selected == 1));

    let _ = reduce(
        &mut state,
        mouse_action(
            MouseEventKind::Down(MouseButton::Left),
            list_rect.x + 1,
            list_rect.y,
        ),
    );
    assert!(matches!(state.overlay, Overlay::MoveChannel(_)));

    state.dismiss_overlay();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let _ = render_app_to_string(&state, 80, 24)?;
    let _ = reduce(
        &mut state,
        mouse_action(MouseEventKind::Down(MouseButton::Left), 0, 0),
    );
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

fn run_sidebar_action_on_channel(
    state: &mut AppState,
    target_id: Uuid,
    wanted: SidebarMenuAction,
) -> Vec<Effect> {
    state.selected_row = find_row(
        state,
        |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == target_id),
    );
    let _ = reduce(state, Action::Key(key(KeyCode::Char('a'))));
    let idx = match &state.overlay {
        Overlay::SidebarActions(m) => m
            .actions
            .iter()
            .position(|a| *a == wanted)
            .unwrap_or_else(|| unreachable!("missing action {wanted:?}")),
        other => unreachable!("expected SidebarActions, got {other:?}"),
    };
    if let Overlay::SidebarActions(m) = &mut state.overlay {
        m.selected = idx;
    }
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn sidebar_actions_dispatches_channel_lifecycle_targeting_selected_non_active_channel()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::ChannelType;
    use kerm_chat_core::channel_lifecycle::ChannelEditField;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state.active_channel_id = Some(Uuid::from_u128(1));
    let target_id = Uuid::from_u128(4);

    for (action, field) in [
        (
            SidebarMenuAction::RenameChannel,
            ChannelEditField::DisplayName,
        ),
        (
            SidebarMenuAction::EditChannelHeader,
            ChannelEditField::Header,
        ),
        (
            SidebarMenuAction::EditChannelPurpose,
            ChannelEditField::Purpose,
        ),
    ] {
        let _ = run_sidebar_action_on_channel(&mut state, target_id, action);
        assert!(matches!(
            &state.overlay,
            Overlay::ChannelEdit(m) if m.channel_id == target_id && m.field == field
        ));
        state.dismiss_overlay();
    }

    let _ = run_sidebar_action_on_channel(
        &mut state,
        target_id,
        SidebarMenuAction::ConvertChannelPrivacy {
            target: ChannelType::Private,
        },
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelPrivacyConfirm(c) if c.channel_id == target_id
    ));
    state.dismiss_overlay();

    let _ = run_sidebar_action_on_channel(&mut state, target_id, SidebarMenuAction::ArchiveChannel);
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelArchiveConfirm(c) if c.channel_id == target_id
    ));
    Ok(())
}

#[test]
fn sidebar_actions_dispatches_browse_and_create_channel() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let target_id = Uuid::from_u128(4);

    let browse_fx =
        run_sidebar_action_on_channel(&mut state, target_id, SidebarMenuAction::BrowseChannels);
    assert!(matches!(state.overlay, Overlay::BrowseChannels(_)));
    assert!(browse_fx.iter().any(|e| matches!(
        e,
        Effect::Query(crate::action::QueryEffect::BrowseChannels(_))
    )));
    state.dismiss_overlay();

    let _ = run_sidebar_action_on_channel(&mut state, target_id, SidebarMenuAction::CreateChannel);
    assert!(matches!(state.overlay, Overlay::CreateChannel(_)));
    Ok(())
}
