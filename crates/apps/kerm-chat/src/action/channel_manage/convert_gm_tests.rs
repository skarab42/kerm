//! Reducer, command, and sidebar action tests for converting a group message into a
//! private channel (`/channel convert [name]` and `Overlay::ConvertGm`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::CurrentUser,
};
use kerm_chat_core::sidebar::SidebarMenuAction;
use ratatui::layout::Rect;
use uuid::Uuid;

use crate::{
    action::{
        Action, ChannelLifecycleAction, Effect, QueryEffect,
        browse_channels_tests::{fixture_channel, seeded_browse_state},
        reduce,
    },
    state::{AppState, BannerKind, FocusPane, Overlay, SidebarRow},
};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn run_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.replace_composer_text(cmd);
    reduce(state, key(KeyCode::Enter))
}

fn seeded_gm_state() -> (AppState, Channel, Channel) {
    let (mut state, general, _) = seeded_browse_state();
    let gm = fixture_channel(55, ChannelType::Group, "gm-hash", "alice, bob");
    state.channels.push(gm.clone());
    state.active_channel_id = Some(gm.id);
    state.rebuild_sidebar();
    (state, gm, general)
}

fn set_guest_user(state: &mut AppState) {
    let guest: Result<CurrentUser, _> = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(999),
        "user_id": 999_u64,
        "username": "guest_user",
        "roles": "system_guest"
    }));
    state.me = guest.ok();
    assert!(state.me.as_ref().is_some_and(CurrentUser::is_guest));
}

fn has_convert_effect(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::Query(QueryEffect::ConvertGroupMessage(_))))
}

fn assert_convert_rejected(state: &mut AppState, cmd: &str, needle: &str) {
    let effects = run_command(state, cmd);
    assert!(!has_convert_effect(&effects));
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && b.text.contains(needle)),
        "expected error containing {needle:?}, got {:?}",
        state.banner
    );
}

#[test]
fn channel_convert_opens_modal_validates_and_submits_with_esc_guard() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gm, _) = seeded_gm_state();

    let effects = run_command(&mut state, "/channel convert");
    assert!(!has_convert_effect(&effects));
    assert!(matches!(
        &state.overlay,
        Overlay::ConvertGm(m) if m.channel_id == gm.id && m.display_name.is_empty() && !m.submitting
    ));

    assert_eq!(reduce(&mut state, key(KeyCode::Enter)), []);
    assert!(matches!(
        &state.overlay,
        Overlay::ConvertGm(m) if m.error.is_some() && !m.submitting
    ));

    for ch in "Platform Squad".chars() {
        reduce(&mut state, key(KeyCode::Char(ch)));
    }
    assert!(matches!(
        &state.overlay,
        Overlay::ConvertGm(m) if m.display_name == "Platform Squad" && m.error.is_none()
    ));

    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::ConvertGroupMessage(p))
            if p.request.channel_id == gm.id
                && p.request.display_name == "Platform Squad"
                && p.request.name == "platform-squad"
    )));
    assert!(matches!(
        &state.overlay,
        Overlay::ConvertGm(m) if m.submitting && m.error.is_none()
    ));

    // Esc does NOT dismiss while submitting.
    assert_eq!(reduce(&mut state, key(KeyCode::Esc)), []);
    assert!(matches!(state.overlay, Overlay::ConvertGm(_)));
}

#[test]
fn channel_convert_with_direct_name_dispatches_effect_and_rejects_invalid_name() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gm, _) = seeded_gm_state();

    assert_convert_rejected(&mut state, "/channel convert !!!", "letter or digit");

    let effects = run_command(&mut state, "/channel convert Incident War Room");
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::ConvertGroupMessage(p))
            if p.request.channel_id == gm.id
                && p.request.display_name == "Incident War Room"
                && p.request.name == "incident-war-room"
    )));
}

#[test]
fn sidebar_actions_opens_convert_gm_modal_for_non_guest_and_hides_for_guest() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gm, _) = seeded_gm_state();

    let gm_row_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Channel(e) if e.channel.id == gm.id));
    assert!(gm_row_idx.is_some());
    state.selected_row = gm_row_idx.unwrap_or(0);
    state.focus = FocusPane::Sidebar;

    reduce(&mut state, key(KeyCode::Char('a')));
    let convert_idx = match &state.overlay {
        Overlay::SidebarActions(modal) => modal
            .actions
            .iter()
            .position(|&a| a == SidebarMenuAction::ConvertGroupToPrivate),
        _ => None,
    };
    assert!(convert_idx.is_some());
    if let Overlay::SidebarActions(modal) = &mut state.overlay {
        modal.selected = convert_idx.unwrap_or(0);
    }
    reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        &state.overlay,
        Overlay::ConvertGm(m) if m.channel_id == gm.id
    ));

    state.dismiss_overlay();
    set_guest_user(&mut state);
    reduce(&mut state, key(KeyCode::Char('a')));
    assert!(matches!(
        &state.overlay,
        Overlay::SidebarActions(modal)
            if !modal.actions.contains(&SidebarMenuAction::ConvertGroupToPrivate)
    ));
}

#[test]
fn channel_convert_blocks_guests_and_non_group_channels() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, general) = seeded_gm_state();

    state.active_channel_id = Some(general.id);
    assert_convert_rejected(&mut state, "/channel convert Ops", "Only group messages");

    let dm = fixture_channel(56, ChannelType::Direct, "u1__u2", "alice");
    state.channels.push(dm.clone());
    state.active_channel_id = Some(dm.id);
    assert_convert_rejected(&mut state, "/channel convert", "Only group messages");

    let (mut guest_state, _, _) = seeded_gm_state();
    set_guest_user(&mut guest_state);
    assert_convert_rejected(&mut guest_state, "/channel convert Ops", "Guest accounts");
}

#[test]
fn group_converted_replaces_channel_unhides_activates_and_refreshes() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gm, _) = seeded_gm_state();
    state
        .hidden_conversations
        .set_group_channel_hidden(gm.id, true);
    run_command(&mut state, "/channel convert");

    let converted = fixture_channel(55, ChannelType::Private, "platform-squad", "Platform Squad");
    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::GroupConverted {
            generation,
            channel: Box::new(converted),
        }),
    );

    assert_eq!(state.overlay, Overlay::None);
    assert!(!state.hidden_conversations.is_channel_hidden(&gm, None));
    assert!(state.channels.iter().any(|ch| {
        ch.id == gm.id
            && ch.kind == ChannelType::Private
            && ch.display_name == "Platform Squad"
            && ch.name == "platform-squad"
    }));
    assert_eq!(state.active_channel_id, Some(gm.id));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| { b.kind == BannerKind::Info && b.text.contains("#Platform Squad") })
    );
}

#[test]
fn group_convert_failed_keeps_modal_open_for_quota_and_generic_errors() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_gm_state();
    let generation = state.workspace_generation;

    run_command(&mut state, "/channel convert");
    for (msg, is_quota, expected) in [
        ("403 Forbidden", true, "workspace plan limit"),
        ("Network timeout", false, "Network timeout"),
    ] {
        if let Overlay::ConvertGm(modal) = &mut state.overlay {
            modal.submitting = true;
        }
        reduce(
            &mut state,
            Action::ChannelLifecycle(ChannelLifecycleAction::GroupConvertFailed {
                generation,
                message: msg.to_owned(),
                is_quota,
            }),
        );
        assert!(matches!(
            &state.overlay,
            Overlay::ConvertGm(m)
                if !m.submitting && m.error.as_deref().is_some_and(|e| e.contains(expected))
        ));
    }

    state.dismiss_overlay();
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::GroupConvertFailed {
            generation,
            message: "Server error".to_owned(),
            is_quota: false,
        }),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && b.text == "Server error")
    );
}

#[test]
fn group_convert_failed_does_not_corrupt_unrelated_create_channel_modal() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_gm_state();
    let generation = state.workspace_generation;

    state.open_overlay(Overlay::CreateChannel(Box::default()));
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::GroupConvertFailed {
            generation,
            message: "Late convert failure".to_owned(),
            is_quota: false,
        }),
    );

    assert!(matches!(
        &state.overlay,
        Overlay::CreateChannel(m) if m.error.is_none() && !m.submitting
    ));
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && b.text == "Late convert failure")
    );
}

#[test]
fn mouse_click_outside_and_cancel_btn_do_not_dismiss_submitting_convert_gm_modal() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_gm_state();

    run_command(&mut state, "/channel convert");
    if let Overlay::ConvertGm(modal) = &mut state.overlay {
        modal.submitting = true;
    }
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(10, 5, 58, 12);
    regions.modal_cancel_btn = Rect::new(40, 15, 14, 1);
    state.layout.set(regions);

    let click = |col, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };

    // Click outside modal and on [Esc] Cancel button while submitting: modal stays open.
    assert_eq!(reduce(&mut state, click(1, 1)), []);
    assert!(matches!(state.overlay, Overlay::ConvertGm(_)));
    assert_eq!(reduce(&mut state, click(42, 15)), []);
    assert!(matches!(state.overlay, Overlay::ConvertGm(_)));

    // Once not submitting, clicking [Esc] Cancel dismisses the modal.
    if let Overlay::ConvertGm(modal) = &mut state.overlay {
        modal.submitting = false;
    }
    assert_eq!(reduce(&mut state, click(42, 15)), []);
    assert_eq!(state.overlay, Overlay::None);
}
