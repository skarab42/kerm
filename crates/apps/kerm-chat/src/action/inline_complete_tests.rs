//! Action and rendering tests for inline `@mention`, `:emoji:`, `~channel`, and slash detail-bar
//! autocomplete in main and thread composers.

use kerm_chat_api::models::{
    channel::Channel,
    emoji::CustomEmoji,
    post::Post,
    user::{CurrentUser, User},
};
use kerm_chat_core::command::ServerCommand;
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use ratatui::{Terminal, backend::TestBackend};
use ratatui_textarea::CursorMove;
use uuid::Uuid;

use super::{Action, reduce};
use crate::state::{AppState, CompletionVisibility, EditingPost, FocusPane};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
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
    let (mut state, ch_id) = crate::test_helpers::ready_general_state();

    let alice = make_user(101, "alice", Some("Alice"));
    let alex = make_user(102, "alex", Some("Alex"));
    let bob = make_user(103, "bob", Some("Bob"));
    let alice_id = alice.id;
    state.users.insert(alice_id, alice);
    state.users.insert(alex.id, alex);
    state.users.insert(bob.id, bob);
    state.stream.buffer.posts = vec![make_post(1, ch_id, alice_id, "hello")];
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
    reduce(&mut state, key(KeyCode::Escape));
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
    reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.completion_visibility, CompletionVisibility::Dismissed);
    assert!(state.editing_post.is_some());

    // Second Esc exits edit mode
    reduce(&mut state, key(KeyCode::Escape));
    assert!(state.editing_post.is_none());
}

#[test]
fn dm_channel_prioritizes_dm_peer_in_mention_completions() {
    let mut state = AppState::new(ThemePreset::Kerm);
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
    let completions = state.completions_for(false);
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
    reduce(&mut state, key(KeyCode::Escape));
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
    assert_ne!(state.completions_for(true), Vec::new());
    reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(
        state.completions_for(true),
        Vec::new(),
        "Enter in thread composer must clear active inline_cycle"
    );
}

fn make_channel(id: u128, kind: &str, slug: &str, display_name: &str) -> Channel {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(1),
        "type": kind,
        "name": slug,
        "display_name": display_name,
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"))
}

fn render_rows(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<Vec<String>, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| crate::ui::draw(frame, state))?;
    let buf = terminal.backend().buffer();
    Ok((0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect())
}

#[test]
fn channel_inline_autocomplete_works_in_main_and_thread_and_ignores_strikethrough() {
    let (mut state, ch_id) = ready_state();
    state
        .channels
        .push(make_channel(201, "O", "town-square", "Town Square"));
    state
        .channels
        .push(make_channel(202, "P", "dev-ops", "DevOps & Infra"));
    state
        .channels
        .push(make_channel(203, "D", "u1__u2", "dm-peer"));
    state.rebuild_sidebar();

    // GFM strikethrough `~~` and `~~strike` must NOT trigger channel autocomplete.
    type_str(&mut state, "~~strike");
    assert_eq!(state.completions_for(false), Vec::new());
    state.clear_composer();

    // Bare `~` lists joined public & private channels (excluding DMs) and Tab cycles through them.
    type_str(&mut state, "see ~");
    let all = state.completions_for(false);
    let labels: Vec<&str> = all.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["🔒 ~dev-ops", "~general", "~town-square"]);

    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.lines(), &["see ~dev-ops ".to_owned()]);
    reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.composer.lines(), &["see ~general ".to_owned()]);
    reduce(&mut state, key(KeyCode::BackTab));
    assert_eq!(state.composer.lines(), &["see ~dev-ops ".to_owned()]);

    // Esc dismisses without clearing text.
    reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.completion_visibility, CompletionVisibility::Dismissed);
    assert_eq!(state.composer.lines(), &["see ~dev-ops ".to_owned()]);

    // Right arrow accepts ghost suffix for `~tow`.
    type_str(&mut state, "~tow");
    assert_eq!(state.completion_visibility, CompletionVisibility::Visible);
    reduce(&mut state, key(KeyCode::Right));
    assert_eq!(
        state.composer.lines(),
        &["see ~dev-ops ~town-square ".to_owned()]
    );

    // Thread composer supports `~channel` completion and `→` acceptance too.
    let root = make_post(99, ch_id, Uuid::from_u128(101), "root post");
    state.open_thread(ch_id, root);
    type_str(&mut state, "check ~dev");
    reduce(&mut state, key(KeyCode::Right));
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("check ~dev-ops ".to_owned())
    );
}

#[test]
fn slash_server_command_detail_bar_renders_and_stacks_below_toast_in_main_and_thread()
-> Result<(), std::convert::Infallible> {
    let (mut state, ch_id) = ready_state();
    state.server_commands = vec![ServerCommand {
        name: "shrug".to_owned(),
        hint: "[message]".to_owned(),
        description: "Appends ¯\\_(ツ)_/¯".to_owned(),
    }];
    state.set_info("Toast notice".to_owned());

    // Main composer at 80x24 and 120x36: detail bar renders above Tab strip, toast stacks above detail bar.
    type_str(&mut state, "/shrug ");
    for (width, height) in [(80, 24), (120, 36)] {
        let rows = render_rows(&state, width, height)?;
        let strip_y = rows
            .iter()
            .position(|r| r.contains("  Tab ") && r.contains("/shrug"));
        let detail_y = rows
            .iter()
            .position(|r| r.contains("/shrug [message] — Appends"));
        let toast_y = rows.iter().position(|r| r.contains("Toast notice"));
        assert!(
            matches!((toast_y, detail_y, strip_y), (Some(t), Some(d), Some(s)) if t < d && d + 1 == s),
            "expected toast < detail < strip at {width}x{height}; got toast={toast_y:?}, detail={detail_y:?}, strip={strip_y:?}"
        );
    }

    // Thread composer at 120x36 (split view) and 80x24 (narrow view with toast).
    let root = make_post(99, ch_id, Uuid::from_u128(101), "root post");
    state.open_thread(ch_id, root);
    type_str(&mut state, "/sh");
    for (width, height) in [(80, 24), (120, 36)] {
        let rows = render_rows(&state, width, height)?;
        let detail_y = rows
            .iter()
            .position(|r| r.contains("/shrug [message] — Appends"));
        let strip_y = rows
            .iter()
            .position(|r| r.contains("  Tab ") && r.contains("/shrug"));
        assert!(
            matches!((detail_y, strip_y), (Some(d), Some(s)) if d + 1 == s),
            "expected thread detail bar directly above strip at {width}x{height}; got detail={detail_y:?}, strip={strip_y:?}"
        );
    }
    Ok(())
}

fn assert_detail_bar_prunes_lower_link(
    state: &mut AppState,
    size: (u16, u16),
    upper_url: &str,
    lower_url: &str,
) -> Result<(), std::convert::Infallible> {
    let _ = render_rows(state, size.0, size.1)?;
    let lower_row = state
        .hyperlink_regions
        .borrow()
        .iter()
        .find(|r| r.url == lower_url)
        .map(|r| r.row);
    assert!(
        lower_row.is_some(),
        "expected baseline lower link {lower_url} to render"
    );

    type_str(state, "/shrug ");
    let rows = render_rows(state, size.0, size.1)?;
    let detail_y = rows
        .iter()
        .position(|r| r.contains("/shrug [message] — Appends"))
        .and_then(|y| u16::try_from(y).ok());
    assert_eq!(detail_y, lower_row);

    let pruned: Vec<(u16, String)> = state
        .hyperlink_regions
        .borrow()
        .iter()
        .map(|r| (r.row, r.url.clone()))
        .collect();
    assert!(
        !pruned.iter().any(|(_, u)| u == lower_url),
        "occluded bottom link {lower_url} must be pruned: {pruned:?}"
    );
    assert!(
        pruned.iter().any(|(_, u)| u == upper_url),
        "upper link {upper_url} above detail bar must remain intact: {pruned:?}"
    );
    Ok(())
}

fn seed_linked_posts(
    ch_id: Uuid,
    uid: Uuid,
    base_id: u128,
    upper_url: &str,
    lower_url: &str,
) -> Vec<Post> {
    let mut posts: Vec<Post> = (0..18_u128)
        .map(|i| make_post(base_id + i, ch_id, uid, &format!("filler {i}")))
        .collect();
    posts.push(make_post(
        base_id + 18,
        ch_id,
        uid,
        &format!("top {upper_url}"),
    ));
    posts.push(make_post(
        base_id + 19,
        ch_id,
        uid,
        &format!("bottom {lower_url}"),
    ));
    posts
}

#[test]
fn completion_detail_bar_prunes_occluded_osc8_hyperlinks_in_main_and_thread()
-> Result<(), std::convert::Infallible> {
    let (mut state, ch_id) = ready_state();
    state.osc8_hyperlinks = true;
    state.server_commands = vec![ServerCommand {
        name: "shrug".to_owned(),
        hint: "[message]".to_owned(),
        description: "Appends ¯\\_(ツ)_/¯".to_owned(),
    }];

    let uid = Uuid::from_u128(101);
    state.stream.buffer.posts = seed_linked_posts(
        ch_id,
        uid,
        1,
        "https://upper.example",
        "https://lower.example",
    );
    state.stream.scroll_from_bottom.set(1);
    assert_detail_bar_prunes_lower_link(
        &mut state,
        (100, 24),
        "https://upper.example",
        "https://lower.example",
    )?;

    let root = make_post(100, ch_id, uid, "root post");
    state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.extend(seed_linked_posts(
            ch_id,
            uid,
            101,
            "https://thread-upper.example",
            "https://thread-lower.example",
        ));
        thread.stream.scroll_from_bottom.set(1);
    }
    assert_detail_bar_prunes_lower_link(
        &mut state,
        (120, 24),
        "https://thread-upper.example",
        "https://thread-lower.example",
    )
}
