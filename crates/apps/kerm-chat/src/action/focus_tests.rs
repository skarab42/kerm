//! Reducer tests for direct pane focus (`Alt+1`..`Alt+5`) and contextual composer focus (`i`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{channel::Channel, post::Post, server::Server, user::CurrentUser};
use kerm_chat_rt::ConnectionState;
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, SessionEffect, reduce};
use crate::state::{
    AppState, CompletionVisibility, FocusPane, MainView, Overlay, QuickSwitcherState,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn alt(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::ALT)
}

fn seeded_state_with_channel() -> (AppState, Uuid, Post) {
    let mut state = AppState::new(ThemePreset::Charm);
    let server: Server = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(1),
    }))
    .unwrap_or_else(|e| unreachable!("valid server fixture: {e}"));
    let me: CurrentUser = serde_json::from_value(json!({
        "id": Uuid::from_u128(10),
        "user_id": 10,
        "username": "alice",
    }))
    .unwrap_or_else(|e| unreachable!("valid user fixture: {e}"));
    let channel: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(20),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "General",
        "name": "general",
    }))
    .unwrap_or_else(|e| unreachable!("valid channel fixture: {e}"));
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(30),
        "channel_id": channel.id,
        "user_id": me.id,
        "message": "root message",
        "create_at": 1_000,
    }))
    .unwrap_or_else(|e| unreachable!("valid post fixture: {e}"));
    let ch_id = channel.id;
    state.servers = vec![server];
    state.me = Some(me);
    state.channels = vec![channel];
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = vec![post.clone()];
    state.rebuild_sidebar();
    (state, ch_id, post)
}

#[test]
fn alt_1_through_5_jump_directly_from_every_pane_including_composers_with_autocomplete() {
    let (mut state, ch_id, post) = seeded_state_with_channel();

    // Without an open thread, Alt+4 and Alt+5 are no-ops.
    state.focus = FocusPane::Composer;
    let _ = reduce(&mut state, Action::Key(alt('4')));
    assert_eq!(state.focus, FocusPane::Composer);
    let _ = reduce(&mut state, Action::Key(alt('5')));
    assert_eq!(state.focus, FocusPane::Composer);

    // Inside Composer with slash autocomplete visible: Alt+1 jumps to Sidebar without mutating text.
    state.replace_composer_text("/he");
    state.completion_visibility = CompletionVisibility::Visible;
    assert!(
        state
            .completions_for(false)
            .iter()
            .any(|c| c.insert == "/help")
    );
    let _ = reduce(&mut state, Action::Key(alt('1')));
    assert_eq!(state.focus, FocusPane::Sidebar);
    assert_eq!(state.composer.lines().join("\n"), "/he");

    // Sidebar -> Alt+2 -> Messages -> Alt+3 -> Composer.
    let _ = reduce(&mut state, Action::Key(alt('2')));
    assert_eq!(state.focus, FocusPane::Messages);
    let _ = reduce(&mut state, Action::Key(alt('3')));
    assert_eq!(state.focus, FocusPane::Composer);

    // Open a thread and verify Alt+4 / Alt+5 and jumping out of ThreadComposer.
    let _ = state.open_thread(ch_id, post);
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(alt('4')));
    assert_eq!(state.focus, FocusPane::ThreadMessages);
    let _ = reduce(&mut state, Action::Key(alt('5')));
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // Inside ThreadComposer with text: Alt+2 jumps to Messages without typing.
    if let Some(t) = state.thread.as_deref_mut() {
        t.composer.insert_str("reply");
    }
    let _ = reduce(&mut state, Action::Key(alt('2')));
    assert_eq!(state.focus, FocusPane::Messages);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n"))
            .as_deref(),
        Some("reply")
    );
}

#[test]
fn alt_focus_shortcuts_adapt_to_threads_view_and_narrow_thread_mode() {
    let (mut state, ch_id, post) = seeded_state_with_channel();

    // Dedicated Threads view: Alt+2 focuses ThreadsList; Alt+3 leaves Threads view back to Composer.
    state.main_view = MainView::Threads;
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(alt('2')));
    assert_eq!(state.focus, FocusPane::ThreadsList);
    assert_eq!(state.main_view, MainView::Threads);

    let _ = reduce(&mut state, Action::Key(alt('3')));
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);

    // Threads view with no active channel: Alt+3 is a safe no-op.
    state.main_view = MainView::Threads;
    state.active_channel_id = None;
    state.focus = FocusPane::ThreadsList;
    let _ = reduce(&mut state, Action::Key(alt('3')));
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.focus, FocusPane::ThreadsList);

    // Narrow thread-only mode: Alt+2 -> ThreadMessages, Alt+3 -> ThreadComposer.
    state.active_channel_id = Some(ch_id);
    state.main_view = MainView::Channel;
    let _ = state.open_thread(ch_id, post);
    let mut regions = state.layout.get();
    regions.narrow_thread_only = true;
    state.layout.set(regions);

    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(alt('2')));
    assert_eq!(state.focus, FocusPane::ThreadMessages);
    let _ = reduce(&mut state, Action::Key(alt('3')));
    assert_eq!(state.focus, FocusPane::ThreadComposer);
}

#[test]
fn alt_focus_shortcuts_are_ignored_when_overlay_is_open() {
    let (mut state, _ch_id, _post) = seeded_state_with_channel();
    state.focus = FocusPane::Composer;

    state.open_overlay(Overlay::Help);
    let _ = reduce(&mut state, Action::Key(alt('1')));
    assert_eq!(state.focus, FocusPane::Composer);
    assert_eq!(state.overlay, Overlay::Help);

    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState::default()));
    let _ = reduce(&mut state, Action::Key(alt('2')));
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(matches!(state.overlay, Overlay::QuickSwitcher(_)));
}

#[test]
fn contextual_i_jumps_to_active_composer_from_sidebar_messages_thread_and_threads_list() {
    let (mut state, ch_id, post) = seeded_state_with_channel();

    // Sidebar -> Composer.
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.focus, FocusPane::Composer);

    // Messages -> Composer.
    state.focus = FocusPane::Messages;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.focus, FocusPane::Composer);

    // ThreadMessages -> ThreadComposer.
    let _ = state.open_thread(ch_id, post.clone());
    state.focus = FocusPane::ThreadMessages;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // ThreadsList with open thread -> ThreadComposer.
    state.main_view = MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // Sidebar in Threads view with open thread -> ThreadComposer.
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // ThreadsList without open thread -> leaves Threads view to channel Composer.
    state.close_thread();
    state.main_view = MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);

    // Narrow thread-only mode from Sidebar or Messages -> ThreadComposer.
    let _ = state.open_thread(ch_id, post);
    let mut regions = state.layout.get();
    regions.narrow_thread_only = true;
    state.layout.set(regions);
    for pane in [FocusPane::Sidebar, FocusPane::Messages] {
        state.focus = pane;
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
        assert_eq!(state.focus, FocusPane::ThreadComposer);
    }
}

#[test]
fn focus_recovery_on_key_emits_wake_realtime_when_connected_or_reconnecting() {
    for conn_state in [
        ConnectionState::Connected,
        ConnectionState::Reconnecting {
            attempt: 1,
            delay_secs: 2,
        },
    ] {
        let (mut state, _ch_id, _post) = seeded_state_with_channel();
        state.terminal_focused = false;
        state.connection_state = conn_state;

        let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));

        assert!(state.terminal_focused);
        assert!(
            effects.contains(&Effect::Session(SessionEffect::WakeRealtime)),
            "expected WakeRealtime on focus recovery"
        );
    }
}

#[test]
fn focus_recovery_on_key_skips_wake_realtime_when_disconnected_or_already_focused() {
    // Disconnected while unfocused: recovers focus, does not wake realtime.
    let (mut state, _ch_id, _post) = seeded_state_with_channel();
    state.terminal_focused = false;
    state.connection_state = ConnectionState::Disconnected;

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert!(state.terminal_focused);
    assert!(!effects.contains(&Effect::Session(SessionEffect::WakeRealtime)));

    // Already focused while connected: normal key press does not wake realtime.
    state.terminal_focused = true;
    state.connection_state = ConnectionState::Connected;

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert!(!effects.contains(&Effect::Session(SessionEffect::WakeRealtime)));
}
