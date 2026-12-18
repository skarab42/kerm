//! Unit and reducer tests for per-channel notification preferences (`/notify channel`, sidebar `n`).

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::{
    ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
    ChannelNotifyProps, ChannelThreadNotify, UpdateChannelNotifyPropsRequest,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember},
        post::Post,
        server::Server,
        user::{CurrentUser, PresenceState},
    },
};
use kerm_chat_core::config::NotifyMode;
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, SessionEffect, WorkspaceAction, notify::maybe_notify_incoming_post,
    params::ChannelNotifyOrigin, reduce,
};
use crate::{
    state::{AppState, ChannelNotifyState, FocusPane, Overlay, SidebarRow},
    test_helpers::render_app_to_string,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn mouse(kind: MouseEventKind, col: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let (me_id, gen_id, dev_id, team_id) = (
        Uuid::from_u128(1),
        Uuid::from_u128(10),
        Uuid::from_u128(20),
        Uuid::from_u128(99),
    );
    let mut state = AppState::new(ThemePreset::Charm);
    state.me = Some(serde_json::from_value::<CurrentUser>(
        json!({"id": me_id, "user_id": 1, "username": "alice", "email": "alice@acme.test"}),
    )?);
    state.servers = vec![serde_json::from_value::<Server>(
        json!({"id": Uuid::from_u128(2), "name": "acme", "display_name": "Acme", "team_id": team_id}),
    )?];
    state.channels = vec![
        serde_json::from_value::<Channel>(
            json!({"id": gen_id, "team_id": team_id, "type": "O", "display_name": "General", "name": "general"}),
        )?,
        serde_json::from_value::<Channel>(
            json!({"id": dev_id, "team_id": team_id, "type": "P", "display_name": "DevOps", "name": "devops"}),
        )?,
    ];
    state.members.insert(gen_id, seeded_member(gen_id, me_id)?);
    state.categories = vec![serde_json::from_value::<ChannelCategory>(
        json!({"id": "custom_1", "user_id": me_id, "team_id": team_id, "type": "custom", "display_name": "Projects", "channel_ids": [dev_id], "muted": true, "collapsed": false}),
    )?];
    state.active_channel_id = Some(gen_id);
    state.rebuild_sidebar();
    Ok((state, me_id, gen_id, dev_id))
}

fn seeded_member(channel_id: Uuid, user_id: Uuid) -> Result<ChannelMember, serde_json::Error> {
    serde_json::from_value(json!({
        "channel_id": channel_id,
        "user_id": user_id,
        "notify_props": {
            "mark_unread": "all", "desktop": "mention", "desktop_threads": "none",
            "push": "all", "push_threads": "all",
            "ignore_channel_mentions": "on", "channel_auto_follow_threads": "on",
            "email": "default"
        }
    }))
}

#[test]
fn slash_notify_channel_opens_modal_and_validates_targets() -> Result<(), serde_json::Error> {
    let (mut state, _, gen_id, dev_id) = seeded_state()?;

    state.replace_composer_text("/notify channel");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let Overlay::ChannelNotify(modal) = &state.overlay else {
        unreachable!("expected Overlay::ChannelNotify");
    };
    assert_eq!(modal.channel_id, gen_id);
    assert_eq!(modal.props.desktop, ChannelNotifyLevel::Mention);
    assert_eq!(modal.props.desktop_threads, ChannelThreadNotify::None);
    assert_eq!(
        modal.props.ignore_channel_mentions,
        ChannelIgnoreMentions::On
    );
    assert_eq!(
        modal.props.channel_auto_follow_threads,
        ChannelAutoFollowThreads::On
    );
    assert_eq!(modal.muted_by_category, None);

    // Named channel inside a muted custom category populates muted_by_category.
    state.dismiss_overlay();
    state.replace_composer_text("/notify channel devops");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let Overlay::ChannelNotify(modal) = &state.overlay else {
        unreachable!("expected Overlay::ChannelNotify for devops");
    };
    assert_eq!(modal.channel_id, dev_id);
    assert_eq!(modal.muted_by_category.as_deref(), Some("Projects"));

    // Custom category is rejected with an error banner.
    state.dismiss_overlay();
    state.replace_composer_text("/notify channel Projects");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Error)
    );

    // Unknown target shows error banner.
    state.clear_banner();
    state.replace_composer_text("/notify channel nonexistent");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Error)
    );
    Ok(())
}

#[test]
fn sidebar_n_shortcut_opens_modal_only_on_channel_rows() -> Result<(), serde_json::Error> {
    let (mut state, _, gen_id, _) = seeded_state()?;
    state.focus = FocusPane::Sidebar;

    let header_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Header(_)))
        .unwrap_or(0);
    state.selected_row = header_idx;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert_eq!(state.overlay, Overlay::None);

    let ch_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Channel(e) if e.channel.id == gen_id))
        .unwrap_or(0);
    state.selected_row = ch_idx;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.channel_id == gen_id));
    Ok(())
}

#[test]
fn modal_keyboard_navigation_cycling_and_submit_block_edits_while_saving()
-> Result<(), serde_json::Error> {
    let (mut state, me_id, gen_id, _) = seeded_state()?;
    state.replace_composer_text("/notify channel");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Right)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Up)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Up)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Left)));

    let Overlay::ChannelNotify(modal) = &state.overlay else {
        unreachable!("expected modal open");
    };
    assert_eq!(modal.selected, ChannelNotifyState::ROW_COUNT - 1);
    assert_eq!(modal.props.mark_unread, ChannelMarkUnread::Mention);
    assert_eq!(modal.props.desktop, ChannelNotifyLevel::None);
    assert_eq!(
        modal.props.channel_auto_follow_threads,
        ChannelAutoFollowThreads::Off
    );

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.saving));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelNotify(m) if m.props.channel_auto_follow_threads == ChannelAutoFollowThreads::Off
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateChannelNotifyProps(p))
            if p.origin == ChannelNotifyOrigin::PreferencesModal
                && p.request.channel_id == gen_id
                && p.request.user_id == me_id
    )));
    Ok(())
}

#[test]
fn modal_handles_api_failure_retry_and_success_preserving_unknown_keys()
-> Result<(), serde_json::Error> {
    let (mut state, me_id, gen_id, _) = seeded_state()?;
    state.replace_composer_text("/notify channel");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelNotifyPropsFailed {
            generation,
            channel_id: gen_id,
            message: "Server error".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelNotify(m) if !m.saving && m.error.as_deref() == Some("Server error")
    ));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Right)));
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.error.is_none()));

    let expected = ChannelNotifyProps {
        mark_unread: ChannelMarkUnread::Mention,
        desktop: ChannelNotifyLevel::None,
        desktop_threads: ChannelThreadNotify::None,
        push: ChannelNotifyLevel::All,
        push_threads: ChannelThreadNotify::All,
        ignore_channel_mentions: ChannelIgnoreMentions::On,
        channel_auto_follow_threads: ChannelAutoFollowThreads::On,
    };
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelNotifyPropsUpdated {
            generation,
            request: UpdateChannelNotifyPropsRequest::from_props(gen_id, me_id, expected),
            origin: ChannelNotifyOrigin::PreferencesModal,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    let member = state
        .members
        .get(&gen_id)
        .unwrap_or_else(|| unreachable!("member exists"));
    assert_eq!(member.parsed_notify_props(), expected);
    assert_eq!(member.notify_props.get("email"), Some(&json!("default")));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Info)
    );
    Ok(())
}

#[test]
fn modal_mouse_click_wheel_and_esc_close_work() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, _, _) = seeded_state()?;
    state.replace_composer_text("/notify channel");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let _ = render_app_to_string(&state, 80, 24)?;
    let regions = state.layout.get();

    // Click row 3 (Mobile push: All -> Mention).
    let row3_y = regions.overlay_list.y + 3;
    let _ = reduce(
        &mut state,
        Action::Mouse(mouse(
            MouseEventKind::Down(MouseButton::Left),
            regions.overlay_list.x + 2,
            row3_y,
        )),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelNotify(m) if m.selected == 3 && m.props.push == ChannelNotifyLevel::Mention
    ));

    // Wheel down moves selection to row 4.
    let _ = reduce(
        &mut state,
        Action::Mouse(mouse(
            MouseEventKind::ScrollDown,
            regions.overlay_list.x + 2,
            row3_y,
        )),
    );
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.selected == 4));

    // Click [Esc] closes modal.
    let _ = reduce(
        &mut state,
        Action::Mouse(mouse(
            MouseEventKind::Down(MouseButton::Left),
            regions.modal_cancel_btn.x,
            regions.modal_cancel_btn.y,
        )),
    );
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn incoming_post_notification_uses_channel_notify_props() -> Result<(), serde_json::Error> {
    let (mut state, me_id, gen_id, _) = seeded_state()?;
    state.terminal_focused = false;
    state.notifications.mode = NotifyMode::All;
    state.notifications.desktop = true;
    state.statuses.insert(me_id, PresenceState::Online);

    // gen_id has desktop = Mention, desktop_threads = None, ignore_channel_mentions = On.
    let plain: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(501),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(2),
        "message": "hello",
        "create_at": 1_700_000_000_000_u64
    }))?;
    assert!(maybe_notify_incoming_post(&mut state, &plain, Instant::now()).is_none());

    let channel_ping: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(502),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(2),
        "message": "hey @channel",
        "create_at": 1_700_000_000_000_u64
    }))?;
    assert!(maybe_notify_incoming_post(&mut state, &channel_ping, Instant::now()).is_none());

    let thread_reply: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(503),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(2),
        "root_id": Uuid::from_u128(500),
        "message": "ping @alice",
        "create_at": 1_700_000_000_000_u64
    }))?;
    assert!(maybe_notify_incoming_post(&mut state, &thread_reply, Instant::now()).is_none());

    let direct_ping: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(504),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(2),
        "message": "ping @alice",
        "create_at": 1_700_000_000_000_u64
    }))?;
    assert!(matches!(
        maybe_notify_incoming_post(&mut state, &direct_ping, Instant::now()),
        Some(Effect::Session(SessionEffect::Notify { .. }))
    ));
    Ok(())
}
