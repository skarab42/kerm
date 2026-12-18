use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_meet_rt::{MediaFlags, MeetEvent, Participant, RoomMessage};
use kerm_tui::{BannerKind, NotifyCapabilities, NotifySettingsState, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};

use super::{Action, Effect, events::handle_meet_event_at, notify::sync_window_title, reduce};
use crate::{
    command::complete_slash,
    config::{MeetNotificationConfig, MeetNotifyMode},
    state::{AppState, Overlay, RoomFocus, Screen},
    ui,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn room_state(mode: MeetNotifyMode) -> (AppState, Instant) {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.notifications.mode = mode;
    let t0 = Instant::now();
    let _ = handle_meet_event_at(
        &mut state,
        MeetEvent::JoinedRoom {
            room: "standup".to_owned(),
            local_endpoint_id: "self-ep".to_owned(),
        },
        t0,
    );
    (state, t0)
}

fn chat_msg(sender: &str, body: &str, is_self: bool) -> RoomMessage {
    RoomMessage {
        sender_id: format!("id-{sender}"),
        sender_nick: sender.to_owned(),
        body: body.to_owned(),
        timestamp_ms: 0,
        is_self,
    }
}

fn participant(endpoint_id: &str, nick: &str, is_self: bool) -> Participant {
    Participant {
        endpoint_id: endpoint_id.to_owned(),
        nick: nick.to_owned(),
        is_self,
        role: None,
        media: MediaFlags::default(),
    }
}

fn submit_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn window_title_tracks_lobby_room_unread_dedup_leave_and_toggle_off() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    assert_eq!(
        sync_window_title(&mut state),
        Some(Effect::SetWindowTitle("kerm-meet".to_owned()))
    );
    assert_eq!(sync_window_title(&mut state), None);

    let t0 = Instant::now();
    let join_effects = handle_meet_event_at(
        &mut state,
        MeetEvent::JoinedRoom {
            room: "standup".to_owned(),
            local_endpoint_id: "self-ep".to_owned(),
        },
        t0,
    );
    assert!(join_effects.contains(&Effect::SetWindowTitle("kerm-meet · standup".to_owned())));

    // Unfocused message increments badge even when mode is Off.
    let _ = reduce(&mut state, Action::FocusChanged(false));
    let msg_effects = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "hello", false)),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(
        msg_effects,
        vec![Effect::SetWindowTitle("(1) kerm-meet · standup".to_owned())]
    );

    // FocusGained clears unread count and restores room title.
    let focus_effects = reduce(&mut state, Action::FocusChanged(true));
    assert_eq!(state.unread_unfocused_chat, 0);
    assert_eq!(
        focus_effects,
        vec![Effect::SetWindowTitle("kerm-meet · standup".to_owned())]
    );

    // Leaving room restores base lobby title.
    let leave_effects = submit_command(&mut state, "/leave");
    assert!(leave_effects.contains(&Effect::DisconnectSession));
    assert!(leave_effects.contains(&Effect::SetWindowTitle("kerm-meet".to_owned())));

    // Toggling title_badge off emits reset once, then nothing.
    state.notifications.title_badge = false;
    assert_eq!(
        sync_window_title(&mut state),
        Some(Effect::SetWindowTitle(String::new()))
    );
    assert_eq!(sync_window_title(&mut state), None);
}

#[test]
fn window_title_prefers_subject_over_raw_uuid() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.launch.from_chat = true;
    state.launch.initial_subject = Some("Sébastien Mischler".to_owned());
    let _ = state.begin_room_join("01a24c51-8001-717c-9d46-f1514a028b70".to_owned());

    let title = sync_window_title(&mut state);
    assert_eq!(
        title,
        Some(Effect::SetWindowTitle(
            "kerm-meet · Sébastien Mischler".to_owned()
        ))
    );

    let t0 = Instant::now();
    let _ = reduce(&mut state, Action::FocusChanged(false));
    let msg_effects = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Sébastien", "bonjour", false)),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(
        msg_effects,
        vec![Effect::SetWindowTitle(
            "(1) kerm-meet · Sébastien Mischler".to_owned()
        )]
    );
}

#[test]
fn title_badge_disabled_from_start_never_emits_title_effects() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.notifications.title_badge = false;
    assert_eq!(sync_window_title(&mut state), None);
    let effects = handle_meet_event_at(
        &mut state,
        MeetEvent::JoinedRoom {
            room: "standup".to_owned(),
            local_endpoint_id: "self-ep".to_owned(),
        },
        Instant::now(),
    );
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::SetWindowTitle(_)))
    );
}

#[test]
fn input_while_unfocused_recovers_focus_and_resets_unread_badge() {
    let (mut state, t0) = room_state(MeetNotifyMode::Chat);
    let _ = reduce(&mut state, Action::FocusChanged(false));
    let _ = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "ping", false)),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(state.unread_unfocused_chat, 1);

    let effects = reduce(&mut state, Action::Paste("hi".to_owned()));
    assert!(state.terminal_focused);
    assert_eq!(state.unread_unfocused_chat, 0);
    assert!(effects.contains(&Effect::SetWindowTitle("kerm-meet · standup".to_owned())));
}

#[test]
fn chat_notifications_respect_focus_self_preview_and_cooldown() {
    let (mut state, t0) = room_state(MeetNotifyMode::Chat);

    // Focused: suppressed.
    let focused = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "ignored", false)),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(focused, Vec::new());

    // Unfocused self message: suppressed.
    let _ = reduce(&mut state, Action::FocusChanged(false));
    let self_msg = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Alice", "my own", true)),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(self_msg, Vec::new());

    // Unfocused remote message: fires alert with preview.
    let first = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "hello team", false)),
        t0 + Duration::from_secs(1),
    );
    assert!(first.iter().any(|e| matches!(
        e,
        Effect::Notify {
            title,
            body,
            desktop: true,
            bell: false,
        } if title == "standup" && body == "Bob: hello team"
    )));

    // Within 3 s cooldown: title updates to (2), but no second alert.
    let throttled = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "second", false)),
        t0 + Duration::from_secs(2),
    );
    assert!(!throttled.iter().any(|e| matches!(e, Effect::Notify { .. })));
    assert!(throttled.contains(&Effect::SetWindowTitle(
        "(2) kerm-meet · standup".to_owned()
    )));

    // Past 3 s cooldown with preview disabled: fires generic body.
    state.notifications.preview = false;
    let after_cooldown = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Bob", "secret", false)),
        t0 + Duration::from_secs(5),
    );
    assert!(after_cooldown.iter().any(|e| matches!(
        e,
        Effect::Notify { body, .. } if !body.contains("secret") && !body.is_empty()
    )));
}

#[test]
fn participant_join_notifications_respect_grace_window_existed_and_self() {
    let (mut state, t0) = room_state(MeetNotifyMode::All);
    let _ = reduce(&mut state, Action::FocusChanged(false));

    let early = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("ep-1", "Bob", false)),
        t0 + Duration::from_secs(2),
    );
    assert_eq!(early, Vec::new());

    let update = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("ep-1", "Bob", false)),
        t0 + Duration::from_secs(5),
    );
    assert_eq!(update, Vec::new());

    let self_join = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("self-ep", "Alice", true)),
        t0 + Duration::from_secs(5),
    );
    assert_eq!(self_join, Vec::new());
}

#[test]
fn participant_join_notifications_respect_mode_and_independent_cooldown() {
    let (mut state, t0) = room_state(MeetNotifyMode::All);
    let _ = reduce(&mut state, Action::FocusChanged(false));

    let joined = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("ep-2", "Claire", false)),
        t0 + Duration::from_secs(5),
    );
    assert!(joined.iter().any(|e| matches!(
        e,
        Effect::Notify { title, body, desktop: true, bell: false }
            if title == "standup" && body.contains("Claire")
    )));

    let throttled = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("ep-3", "Dan", false)),
        t0 + Duration::from_secs(6),
    );
    assert_eq!(throttled, Vec::new());

    let chat_still_fires = handle_meet_event_at(
        &mut state,
        MeetEvent::MessageReceived(chat_msg("Claire", "hi", false)),
        t0 + Duration::from_secs(6),
    );
    assert!(
        chat_still_fires
            .iter()
            .any(|e| matches!(e, Effect::Notify { .. }))
    );

    state.notifications.mode = MeetNotifyMode::Chat;
    let chat_mode_join = handle_meet_event_at(
        &mut state,
        MeetEvent::ParticipantUpserted(participant("ep-4", "Eve", false)),
        t0 + Duration::from_secs(12),
    );
    assert_eq!(chat_mode_join, Vec::new());
}

#[test]
fn slash_notify_command_and_autocomplete_work() {
    let completions = complete_slash(
        "/notify ",
        &kerm_tui::ThemeRegistry::builtin(),
        &kerm_tui::KeymapRegistry::built_in(),
    );
    let inserts: Vec<&str> = completions.iter().map(|c| c.insert.as_str()).collect();
    assert_eq!(
        inserts,
        vec!["/notify off", "/notify chat", "/notify all", "/notify test"]
    );

    let (mut state, _) = room_state(MeetNotifyMode::Off);
    let effects = submit_command(&mut state, "/notify chat");
    assert_eq!(state.notifications.mode, MeetNotifyMode::Chat);
    assert_eq!(state.banner_kind, BannerKind::Info);
    assert!(effects.contains(&Effect::SaveNotifications(state.notifications)));
    let info_frame = draw_to_string(&state, 100, 30);
    assert!(info_frame.contains("• "), "info toast should render `•`");
    assert!(!info_frame.contains("! "), "info toast must not render `!`");

    // Test notification falls back to desktop=true when both desktop and bell are false.
    state.notifications.desktop = false;
    state.notifications.bell = false;
    let test_effects = submit_command(&mut state, "/notify test");
    assert_eq!(state.banner_kind, BannerKind::Info);
    assert!(test_effects.iter().any(|e| matches!(
        e,
        Effect::Notify {
            desktop: true,
            bell: false,
            ..
        }
    )));

    // Invalid arg right after an info banner switches to BannerKind::Error (`!`).
    let invalid = submit_command(&mut state, "/notify bogus");
    assert_eq!(invalid, Vec::new());
    assert_eq!(state.banner_kind, BannerKind::Error);
    assert!(
        state
            .banner
            .as_deref()
            .is_some_and(|b| b.contains("/notify"))
    );
    let err_frame = draw_to_string(&state, 100, 30);
    assert!(err_frame.contains("! "), "error toast should render `!`");

    // Empty `/notify` opens modal at current mode index.
    let open = submit_command(&mut state, "/notify");
    assert_eq!(open, Vec::new());
    assert_eq!(
        state.overlay,
        Overlay::NotifySettings(NotifySettingsState { selected: 1 })
    );
}

fn draw_to_string(state: &AppState, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height))
        .unwrap_or_else(|err| unreachable!("test terminal: {err}"));
    terminal
        .draw(|frame| ui::draw(frame, state))
        .unwrap_or_else(|err| unreachable!("draw frame: {err}"));
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn notify_modal_keyboard_and_render_work_at_80x24_and_120x36() {
    let (mut state, _) = room_state(MeetNotifyMode::Chat);
    state.notify_caps = NotifyCapabilities::detect_from_env(|k| match k {
        "TERM_PROGRAM" => Some("ghostty".to_owned()),
        "TMUX" => Some("/tmp/tmux".to_owned()),
        _ => None,
    });
    let _ = submit_command(&mut state, "/notify");

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert_eq!(
        state.overlay,
        Overlay::NotifySettings(NotifySettingsState { selected: 2 })
    );
    let activate = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert_eq!(state.notifications.mode, MeetNotifyMode::All);
    assert!(activate.contains(&Effect::SaveNotifications(state.notifications)));
    let test_fx = reduce(&mut state, Action::Key(key(KeyCode::Char('t'))));
    assert!(test_fx.iter().any(|e| matches!(e, Effect::Notify { .. })));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = draw_to_string(&state, w, h);
        assert!(
            out.contains("OSC 777 (Ghostty) (tmux)"),
            "missing backend at {w}x{h}"
        );
        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert_eq!(regions.notify_list.height, 10);
        assert!(regions.modal_cancel_btn.width > 0);
    }
}

#[test]
fn notify_modal_mouse_toggles_scrolls_and_closes() {
    let (mut state, _) = room_state(MeetNotifyMode::All);
    let _ = submit_command(&mut state, "/notify");
    let _ = draw_to_string(&state, 100, 30);

    let regions = state.layout.get();
    let click_bell = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: regions.notify_list.x + 4,
            row: regions.notify_list.y + 7,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert!(state.notifications.bell);
    assert!(
        click_bell.contains(&Effect::SaveNotifications(MeetNotificationConfig {
            mode: MeetNotifyMode::All,
            desktop: true,
            bell: true,
            title_badge: true,
            preview: true,
        }))
    );

    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: regions.notify_list.x + 4,
            row: regions.notify_list.y + 7,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(
        state.overlay,
        Overlay::NotifySettings(NotifySettingsState { selected: 5 })
    );
    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: regions.modal_cancel_btn.x,
            row: regions.modal_cancel_btn.y,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
}
