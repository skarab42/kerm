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

fn help_bar_line(rendered: &str) -> &str {
    rendered.lines().last().unwrap_or("")
}

fn assert_help_bar(help: &str, expected: &[&str], forbidden: &[&str]) {
    for needle in expected {
        assert!(help.contains(needle), "expected `{needle}` in: {help}");
    }
    for needle in forbidden {
        assert!(
            !help.contains(needle),
            "did not expect `{needle}` in: {help}"
        );
    }
}

fn make_post(
    id: u128,
    ch_id: Uuid,
    message: &str,
    create_at: u64,
    ephemeral: bool,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": if ephemeral { Uuid::nil() } else { Uuid::from_u128(999) },
        "message": message,
        "type": if ephemeral { EPHEMERAL_POST_TYPE } else { "" },
        "create_at": create_at,
    }))
}

fn rich_ephemeral_post(ch_id: Uuid) -> Result<Post, serde_json::Error> {
    let wide_code = format!("```text\n{}\n```", "x".repeat(140));
    make_post(
        201,
        ch_id,
        &format!("See https://example.com\n{wide_code}"),
        1_765_026_100_000,
        true,
    )
}

#[test]
fn ephemeral_help_bar_in_channel_shows_dismiss_copy_media_and_pan()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_channel_state()?;
    let rich_eph = rich_ephemeral_post(ch_id)?;
    let eph_id = rich_eph.id;
    state.stream.buffer.posts = vec![rich_eph];
    state.stream.bump_revision();
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(eph_id);

    let frame = render_to_string(&state, 160, 36)?;
    assert_help_bar(
        help_bar_line(&frame),
        &["Dismiss", "Copy", "Open", "Pan"],
        &["Thread", "Edit", "Delete", "React", "Save"],
    );
    Ok(())
}

#[test]
fn ephemeral_help_bar_in_thread_adds_close_and_uses_distinct_french_labels()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id) = seeded_channel_state()?;
    let rich_eph = rich_ephemeral_post(ch_id)?;
    let eph_id = rich_eph.id;
    let root = make_post(202, ch_id, "Thread root", 1_765_026_000_000, false)?;
    state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.push(rich_eph);
        thread.stream.bump_revision();
        thread.stream.selected_post_id = Some(eph_id);
    }
    state.focus = FocusPane::ThreadMessages;

    {
        let _en = crate::i18n::TestLocaleGuard::set("en");
        let frame = render_to_string(&state, 160, 36)?;
        assert_help_bar(
            help_bar_line(&frame),
            &["Dismiss", "Copy", "Open", "Pan", "Close"],
            &["Thread", "Edit", "Delete", "React", "Save"],
        );
    }
    {
        let _fr = crate::i18n::TestLocaleGuard::set("fr");
        let frame = render_to_string(&state, 160, 36)?;
        assert_help_bar(
            help_bar_line(&frame),
            &["Masquer", "Copier", "Fermer"],
            &["Éditer", "Supprimer", "Réagir", "Sauver"],
        );
    }
    Ok(())
}

#[test]
fn regular_post_help_bar_preserves_all_standard_message_hints()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_channel_state()?;
    let regular = make_post(301, ch_id, "Hello channel", 1_765_026_000_000, false)?;
    let post_id = regular.id;
    state.stream.buffer.posts = vec![regular];
    state.stream.bump_revision();
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post_id);

    let frame = render_to_string(&state, 160, 36)?;
    assert_help_bar(
        help_bar_line(&frame),
        &["Thread", "Edit", "Delete", "React", "Copy", "Save"],
        &["Dismiss"],
    );
    Ok(())
}

#[test]
fn unread_divider_ignores_ephemeral_posts_and_anchors_on_first_real_unread_post()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_channel_state()?;
    let read_post = make_post(401, ch_id, "Already read", 1_765_026_000_000, false)?;
    let ephemeral_post = make_post(402, ch_id, "Local ephemeral reply", 1_765_026_060_000, true)?;
    state.unread_divider_at = Some(1_765_026_000_000);
    state.stream.buffer.posts = vec![read_post.clone(), ephemeral_post.clone()];
    state.stream.bump_revision();

    let only_ephemeral = render_to_string(&state, 120, 36)?;
    assert!(
        !only_ephemeral.contains("New messages"),
        "ephemeral post alone must not render unread divider:\n{only_ephemeral}"
    );

    let real_unread = make_post(403, ch_id, "First real unread", 1_765_026_120_000, false)?;
    state.stream.buffer.posts = vec![read_post, ephemeral_post, real_unread];
    state.stream.bump_revision();

    let with_real_unread = render_to_string(&state, 120, 36)?;
    let eph_pos = with_real_unread
        .find("Local ephemeral reply")
        .ok_or("missing ephemeral post")?;
    let divider_pos = with_real_unread
        .find("New messages")
        .ok_or("missing unread divider")?;
    let unread_pos = with_real_unread
        .find("First real unread")
        .ok_or("missing real unread post")?;
    assert!(
        eph_pos < divider_pos && divider_pos < unread_pos,
        "expected unread divider after ephemeral post and before first real unread post:\n{with_real_unread}"
    );
    Ok(())
}
