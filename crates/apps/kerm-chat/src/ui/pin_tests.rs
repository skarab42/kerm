//! Deterministic `TestBackend` rendering tests for the post pinned indicator (`📌 Pinned` /
//! `📌 Épinglé`) on ungrouped posts, grouped posts, thread streams, and `NO_COLOR` mode.

use kerm_chat_api::models::{channel::Channel, post::Post, user::User};
use kerm_tui::{Theme, ThemePreset};
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Buffer,
    style::{Color, Modifier},
};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::state::{AppState, FocusPane, LoadStatus, Overlay};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn draw_buffer(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<Buffer, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok(terminal.backend().buffer().clone())
}

fn buffer_text(buf: &Buffer) -> String {
    let (w, h) = (buf.area.width, buf.area.height);
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn seeded_pin_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(901), "team_id": Uuid::from_u128(900),
        "type": "O", "display_name": "general", "name": "general",
    }))?;
    let alice: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(902), "username": "alice",
        "first_name": "Alice", "last_name": "Martin",
    }))?;
    let (ch_id, alice_id) = (ch.id, alice.id);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.users.insert(alice_id, alice);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();
    Ok((state, ch_id, alice_id))
}

fn make_post(
    (id, ch_id, user_id): (Uuid, Uuid, Uuid),
    message: &str,
    create_at: u64,
    is_pinned: bool,
    edit_at: Option<u64>,
) -> Post {
    let mut post = crate::test_helpers::test_post(id, ch_id, user_id, message);
    post.create_at = create_at;
    post.is_pinned = is_pinned;
    post.edit_at = edit_at;
    post
}

fn assert_pinned_badge_at_sizes(
    state: &AppState,
    label: &str,
    min_lines: usize,
    extra: Option<&str>,
) -> TestResult {
    for (w, h) in [(80, 24), (120, 36)] {
        let out = buffer_text(&draw_buffer(state, w, h)?);
        let count = out
            .lines()
            .filter(|line| line.contains('📌') && line.contains(label))
            .count();
        assert!(
            count >= min_lines,
            "expected >= {min_lines} pinned lines for `{label}` at {w}x{h}, found {count}:\n{out}"
        );
        if let Some(needle) = extra {
            assert!(
                out.contains(needle),
                "missing `{needle}` at {w}x{h}:\n{out}"
            );
        }
    }
    Ok(())
}

#[test]
fn renders_pinned_badge_on_ungrouped_and_grouped_posts_at_80x24_and_120x36() -> TestResult {
    let (mut state, ch_id, alice_id) = seeded_pin_state()?;
    let base_ts = 1_765_026_000_000_u64;
    let p1 = make_post(
        (Uuid::from_u128(910), ch_id, alice_id),
        "First ungrouped pinned",
        base_ts,
        true,
        None,
    );
    let p2 = make_post(
        (Uuid::from_u128(911), ch_id, alice_id),
        "Second grouped pinned",
        base_ts + 30_000,
        true,
        Some(base_ts + 45_000),
    );
    let mut reply = make_post(
        (Uuid::from_u128(912), ch_id, alice_id),
        "Pinned thread reply",
        base_ts + 60_000,
        true,
        None,
    );
    reply.root_id = Some(p1.id);
    state.stream.buffer.posts = vec![p1.clone(), p2];
    state.stream.selected_post_id = Some(p1.id);

    for (locale, label, edited) in [("en", "Pinned", "(edited)"), ("fr", "Épinglé", "(édité)")]
    {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        state.thread = None;
        state.stream.bump_revision();
        assert_pinned_badge_at_sizes(&state, label, 2, Some(edited))?;

        state.open_thread(ch_id, p1.clone());
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.stream.buffer.posts.push(reply.clone());
            thread.stream.bump_revision();
        }
        state.focus = FocusPane::ThreadMessages;
        assert_pinned_badge_at_sizes(&state, label, 2, None)?;
    }
    Ok(())
}

fn assert_no_color_pinned_cells(buf: &Buffer) {
    let mut found = false;
    for y in 0..buf.area.height {
        for x in 0..buf.area.width.saturating_sub(5) {
            if buf[(x, y)].symbol() == "P"
                && buf[(x + 1, y)].symbol() == "i"
                && buf[(x + 2, y)].symbol() == "n"
            {
                let cell = &buf[(x, y)];
                assert_eq!(cell.fg, Color::Reset);
                assert_eq!(cell.bg, Color::Reset);
                assert!(
                    cell.modifier
                        .contains(Modifier::BOLD | Modifier::UNDERLINED),
                    "expected BOLD|UNDERLINED in NO_COLOR mode, got {:?}",
                    cell.modifier
                );
                found = true;
            }
        }
    }
    assert!(found, "did not locate styled Pinned cell");
}

#[test]
fn renders_pinned_badge_cleanly_under_no_color_theme() -> TestResult {
    let (mut state, ch_id, alice_id) = seeded_pin_state()?;
    state.theme = Theme::monochrome();
    let base_ts = 1_765_026_000_000_u64;
    state.stream.buffer.posts = vec![
        make_post(
            (Uuid::from_u128(920), ch_id, alice_id),
            "Ungrouped monochrome",
            base_ts,
            true,
            None,
        ),
        make_post(
            (Uuid::from_u128(921), ch_id, alice_id),
            "Grouped monochrome",
            base_ts + 15_000,
            true,
            None,
        ),
    ];

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    for (w, h) in [(80, 24), (120, 36)] {
        let buf = draw_buffer(&state, w, h)?;
        assert!(buffer_text(&buf).matches("Pinned").count() >= 2);
        assert_no_color_pinned_cells(&buf);
    }
    Ok(())
}

#[test]
fn help_bar_and_help_modal_render_pin_shortcut_and_command_at_80x24() -> TestResult {
    let (mut state, ch_id, alice_id) = seeded_pin_state()?;
    let p1 = make_post(
        (Uuid::from_u128(930), ch_id, alice_id),
        "Hello",
        1_765_026_000_000,
        false,
        None,
    );
    state.stream.buffer.posts.push(p1.clone());
    state.stream.selected_post_id = Some(p1.id);
    state.focus = FocusPane::Messages;

    for (locale, bar_hint) in [("en", "P Pin"), ("fr", "P Épingler")] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let out = buffer_text(&draw_buffer(&state, 120, 36)?);
        assert!(out.contains(bar_hint), "missing `{bar_hint}` ({locale})");
    }

    state.overlay = Overlay::Help;
    for locale in ["en", "fr"] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let out = buffer_text(&draw_buffer(&state, 80, 24)?);
        assert!(
            out.contains("/mute | /unmute | /pin"),
            "missing /pin ({locale})"
        );
    }
    Ok(())
}
