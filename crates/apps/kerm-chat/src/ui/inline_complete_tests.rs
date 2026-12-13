//! `TestBackend` UI render tests for inline `@mention` and `:emoji:` autocomplete in main and
//! thread composers at 80×24 and 120×36.

use kerm_chat_api::models::{channel::Channel, emoji::CustomEmoji, post::Post, user::User};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use super::draw;
use crate::state::{AppState, LoadStatus};

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok((0..height)
        .map(|y| {
            (0..width)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn state_with_users_and_emojis() -> (AppState, Uuid) {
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

    let alice_id = Uuid::from_u128(101);
    state.users.insert(
        alice_id,
        User {
            id: alice_id,
            user_id: None,
            username: "alice".to_owned(),
            first_name: Some("Alice".to_owned()),
            last_name: None,
            nickname: None,
            is_bot: false,
            delete_at: 0,
            public_picture_url: None,
        },
    );
    state.custom_emojis.push(CustomEmoji {
        id: "1".to_owned(),
        name: "rocket_boost".to_owned(),
    });
    (state, ch_id)
}

#[test]
fn inline_mention_and_emoji_strips_and_ghost_render_without_layout_shift_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let (mut state, _) = state_with_users_and_emojis();

    let _ = render_to_string(&state, 80, 24)?;
    let baseline_stream = state.layout.get().messages_stream;

    state.replace_composer_text("Hi @al");
    let mention_80 = render_to_string(&state, 80, 24)?;
    assert_eq!(
        state.layout.get().messages_stream,
        baseline_stream,
        "mention completion strip must not shift stream layout"
    );
    assert!(mention_80.contains("[Tab]"));
    assert!(mention_80.contains("@alice"));
    assert!(mention_80.contains("ice"), "expected ghost suffix 'ice'");

    state.replace_composer_text("Ship :roc");
    let emoji_80 = render_to_string(&state, 80, 24)?;
    assert_eq!(state.layout.get().messages_stream, baseline_stream);
    assert!(emoji_80.contains("[Tab]"));
    assert!(emoji_80.contains(":rocket:"));
    assert!(emoji_80.contains("ket:"), "expected ghost suffix 'ket:'");

    let emoji_120 = render_to_string(&state, 120, 36)?;
    assert!(emoji_120.contains("[Tab]"));
    assert!(emoji_120.contains(":rocket:"));
    assert!(emoji_120.contains(":rocket_boost:"));
    Ok(())
}

#[test]
fn thread_composer_inline_completions_render_at_80x24_and_120x36_without_layout_shift()
-> Result<(), std::convert::Infallible> {
    let (mut state, ch_id) = state_with_users_and_emojis();
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(50),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(101),
        "message": "root thread post",
        "create_at": 1_765_026_000_000_u64,
    }))
    .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"));
    state.open_thread(ch_id, root);

    let _ = render_to_string(&state, 120, 36)?;
    let baseline_thread_stream = state.layout.get().thread_stream;

    state.replace_thread_composer_text("ping @al");
    let split_120 = render_to_string(&state, 120, 36)?;
    assert_eq!(
        state.layout.get().thread_stream,
        baseline_thread_stream,
        "thread inline completion strip must not shift thread stream layout"
    );
    assert!(split_120.contains("[Tab]"));
    assert!(split_120.contains("@alice"));
    assert!(split_120.contains("ice"));

    state.replace_thread_composer_text("go :roc");
    let narrow_80 = render_to_string(&state, 80, 24)?;
    assert!(narrow_80.contains("[Tab]"));
    assert!(narrow_80.contains(":rocket:"));
    assert!(narrow_80.contains("ket:"));
    Ok(())
}
