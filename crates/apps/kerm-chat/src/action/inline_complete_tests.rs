//! Action tests for inline `@mention` and `:emoji:` autocomplete in main and thread composers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    channel::Channel,
    emoji::CustomEmoji,
    post::Post,
    user::{CurrentUser, User},
};
use kerm_tui::ThemePreset;
use ratatui_textarea::CursorMove;
use uuid::Uuid;

use super::{Action, reduce};
use crate::state::{AppState, CompletionVisibility, EditingPost, FocusPane, LoadStatus};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_str(state: &mut AppState, text: &str) {
    for ch in text.chars() {
        reduce(state, key(KeyCode::Char(ch)));
    }
}

fn make_user(id: u128, username: &str, nick: Option<&str>) -> User {
    User {
        id: Uuid::from_u128(id),
        user_id: None,
        username: username.to_owned(),
        first_name: None,
        last_name: None,
        nickname: nick.map(str::to_owned),
        is_bot: false,
        delete_at: 0,
        public_picture_url: None,
    }
}

fn make_post(id: u128, channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": user_id,
        "message": message,
        "create_at": 1_765_026_000_000_u64,
    }))
    .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"))
}

fn ready_state() -> (AppState, Uuid) {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "general",
        "name": "general"
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"));
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let alice = make_user(101, "alice", Some("Alice"));
    let alex = make_user(102, "alex", Some("Alex"));
    let bob = make_user(103, "bob", Some("Bob"));
    let alice_id = alice.id;
    state.users.insert(alice_id, alice);
    state.users.insert(alex.id, alex);
    state.users.insert(bob.id, bob);
    state.stream.posts = vec![make_post(1, ch_id, alice_id, "hello")];
    state.custom_emojis = vec![CustomEmoji {
        id: "e1".to_owned(),
        name: "rocket_custom".to_owned(),
    }];
    (state, ch_id)
}

#[test]
fn main_composer_tab_cycles_mentions_right_accepts_ghost_and_esc_dismisses() {
    let (mut state, _) = ready_state();
    type_str(&mut state, "Hi @al");

    // First Tab inserts @alice (channel author ranks ahead of @alex)
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.lines(), &["Hi @alice ".to_owned()]);
    assert_eq!(state.focus, FocusPane::Composer);

    // Second Tab cycles to @all (built-in tier 1), third Tab cycles to @alex (workspace tier 2)
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.lines(), &["Hi @all ".to_owned()]);
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.lines(), &["Hi @alex ".to_owned()]);

    // Shift+Tab cycles back to @all, then @alice
    reduce(&mut state, key(KeyCode::BackTab));
    assert_eq!(state.composer.lines(), &["Hi @all ".to_owned()]);
    reduce(&mut state, key(KeyCode::BackTab));
    assert_eq!(state.composer.lines(), &["Hi @alice ".to_owned()]);

    // Esc dismisses strip without clearing composer text
    reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(state.completion_visibility, CompletionVisibility::Dismissed);
    assert_eq!(state.composer.lines(), &["Hi @alice ".to_owned()]);

    // Typing :rocke re-enables visibility; Right arrow accepts ghost suffix
    type_str(&mut state, ":rocke");
    assert_eq!(state.completion_visibility, CompletionVisibility::Visible);
    reduce(&mut state, key(KeyCode::Right));
    assert_eq!(state.composer.lines(), &["Hi @alice :rocket: ".to_owned()]);
}

#[test]
fn main_composer_supports_multiline_midline_and_edit_mode_inline_completion() {
    let (mut state, ch_id) = ready_state();
    state.editing_post = Some(EditingPost {
        post_id: Uuid::from_u128(50),
        channel_id: ch_id,
        in_thread: false,
    });
    state.replace_composer_text("line 1\nping @al please\nline 3");
    state.composer.move_cursor(CursorMove::Jump(1, 8));

    // Tab replaces only @al on row 1, preserving other lines and trailing text
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(
        state.composer.lines(),
        &[
            "line 1".to_owned(),
            "ping @alice  please".to_owned(),
            "line 3".to_owned(),
        ]
    );
    assert_eq!(
        (state.composer.cursor().0, state.composer.cursor().1),
        (1, 12)
    );

    // Esc dismisses completion strip first without exiting edit mode
    reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(state.completion_visibility, CompletionVisibility::Dismissed);
    assert!(state.editing_post.is_some());

    // Second Esc exits edit mode
    reduce(&mut state, key(KeyCode::Esc));
    assert!(state.editing_post.is_none());
}

#[test]
fn dm_channel_prioritizes_dm_peer_in_mention_completions() {
    let mut state = AppState::new(ThemePreset::Charm);
    let me_id = Uuid::from_u128(1);
    let peer_id = Uuid::from_u128(2);
    let other_id = Uuid::from_u128(3);
    state.me = Some(
        serde_json::from_value::<CurrentUser>(serde_json::json!({
            "id": me_id,
            "user_id": 1,
            "username": "me"
        }))
        .unwrap_or_else(|err| unreachable!("valid current user: {err}")),
    );
    let dm: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(20),
        "team_id": Uuid::from_u128(1),
        "type": "D",
        "display_name": "zara",
        "name": format!("{me_id}__{peer_id}")
    }))
    .unwrap_or_else(|err| unreachable!("valid dm fixture: {err}"));
    state.active_channel_id = Some(dm.id);
    state.channels = vec![dm];
    state.users.insert(peer_id, make_user(2, "zara", None));
    state.users.insert(other_id, make_user(3, "aaron", None));
    state.rebuild_sidebar();

    type_str(&mut state, "@");
    let completions = state.composer_completions();
    assert_eq!(
        completions.first().map(|c| c.label.as_str()),
        Some("@zara"),
        "active DM peer should rank first on bare @"
    );
}

#[test]
fn thread_composer_tab_completes_inline_vs_cycles_focus_and_esc_dismisses() {
    let (mut state, ch_id) = ready_state();
    let root = make_post(99, ch_id, Uuid::from_u128(101), "root post");
    state.open_thread(ch_id, root);
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // No completions -> Tab cycles focus pane away from ThreadComposer
    reduce(&mut state, key(KeyCode::Tab));
    assert_ne!(state.focus, FocusPane::ThreadComposer);

    // Refocus ThreadComposer and type @al
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();
    type_str(&mut state, "reply @al");

    // Tab completes inline mention without changing focus
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("reply @alice ".to_owned())
    );

    // Esc dismisses strip without clearing thread composer or closing thread
    reduce(&mut state, key(KeyCode::Esc));
    assert!(state.thread.is_some());
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| (t.completion_visibility, t.composer.lines().join("\n"))),
        Some((CompletionVisibility::Dismissed, "reply @alice ".to_owned()))
    );

    // Typing :rocke and pressing Right accepts ghost emoji completion
    type_str(&mut state, ":rocke");
    reduce(&mut state, key(KeyCode::Right));
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("reply @alice :rocket: ".to_owned())
    );

    // Tab activates inline_cycle; pressing Enter must clear inline_cycle so no stale strip remains
    type_str(&mut state, "@al");
    reduce(&mut state, key(KeyCode::Tab));
    assert_ne!(state.thread_completions(), Vec::new());
    reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(
        state.thread_completions(),
        Vec::new(),
        "Enter in thread composer must clear active inline_cycle"
    );
}
