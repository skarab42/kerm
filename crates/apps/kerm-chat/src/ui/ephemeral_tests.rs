//! Deterministic `TestBackend` rendering tests for inline ephemeral posts.

use kerm_chat_api::models::{
    channel::Channel,
    post::{EPHEMERAL_POST_TYPE, Post},
};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::state::{AppState, FocusPane, LoadStatus};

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

fn seeded_channel_state() -> Result<(AppState, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_id))
}

fn sample_ephemeral_posts(ch_id: Uuid) -> Result<(Post, Post), serde_json::Error> {
    let system_eph: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(101),
        "channel_id": ch_id,
        "user_id": Uuid::nil(),
        "message": "You have no upcoming reminders.",
        "type": EPHEMERAL_POST_TYPE,
        "create_at": 1_765_026_000_000_u64,
    }))?;
    let override_eph: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(102),
        "channel_id": ch_id,
        "user_id": Uuid::nil(),
        "message": "",
        "type": EPHEMERAL_POST_TYPE,
        "create_at": 1_765_026_060_000_u64,
        "props": {
            "from_bot": "true",
            "override_username": "DeployBot",
            "attachments": [{
                "color": "#3874FF",
                "title": "Upcoming Reminders",
                "text": "Review PR #187 at 15:00"
            }]
        }
    }))?;
    Ok((system_eph, override_eph))
}

#[test]
fn ephemeral_post_renders_gutter_tag_author_attachment_and_selection_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_channel_state()?;
    let (system_eph, override_eph) = sample_ephemeral_posts(ch_id)?;
    let override_id = override_eph.id;
    state.stream.buffer.posts = vec![system_eph, override_eph];
    state.stream.bump_revision();

    let wide = render_to_string(&state, 120, 36)?;
    for needle in [
        "┆",
        "System",
        "BOT",
        "(Only visible to you)",
        "DeployBot",
        "Upcoming Reminders",
        "Review PR #187 at 15:00",
    ] {
        assert!(wide.contains(needle), "expected `{needle}` in:\n{wide}");
    }

    let compact = render_to_string(&state, 80, 24)?;
    for needle in ["┆", "(Only visible to you)", "Upcoming Reminders"] {
        assert!(
            compact.contains(needle),
            "expected `{needle}` in:\n{compact}"
        );
    }

    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(override_id);
    let selected = render_to_string(&state, 120, 36)?;
    assert!(
        selected
            .lines()
            .any(|line| line.contains("┃") && line.contains("DeployBot")),
        "expected selected heavy gutter on DeployBot header in:\n{selected}"
    );
    Ok(())
}
