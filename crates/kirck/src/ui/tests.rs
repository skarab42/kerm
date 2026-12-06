//! `TestBackend` rendering tests for the `kirck` TUI.

use kchat_api::models::{channel::Channel, post::Post};
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use super::draw;
use crate::{
    state::{AppState, FocusPane, LoadStatus, Overlay, PaginationState, QuickSwitcherState},
    theme::ThemePreset,
};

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

fn make_post(
    id: u128,
    channel_id: Uuid,
    message: &str,
    create_at: u64,
) -> Result<Post, serde_json::Error> {
    let json = serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": message,
        "create_at": create_at,
    });
    serde_json::from_value(json)
}

#[test]
fn wrapped_messages_keep_newest_tail_visible_and_strip_ansi_escapes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general\u001b[2J","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let long_body = "word ".repeat(45);
    state.posts = vec![
        make_post(1, ch_id, &long_body, 1_765_026_000_000)?,
        make_post(2, ch_id, &long_body, 1_765_026_010_000)?,
        make_post(3, ch_id, &long_body, 1_765_026_020_000)?,
        make_post(
            4,
            ch_id,
            &format!("\x1b]52;c;ZGF0YQ==\x07{long_body}FINAL_TAIL_MARKER"),
            1_765_026_030_000,
        )?,
    ];
    state.posts_revision = 2;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("FINAL_TAIL_MARKER"));
    assert!(!out.contains('\x1b'));
    assert!(!out.contains('\x07'));
    assert!(state.last_max_scroll.get() > 0);
    Ok(())
}

#[test]
fn error_toast_wraps_and_help_bar_is_pane_aware_on_80x24() -> Result<(), Box<dyn std::error::Error>>
{
    let mut state = AppState::new(ThemePreset::Charm);
    state.load_status = LoadStatus::Ready;
    state.set_error("Network error: unable to reach kchat.infomaniak.com.".to_owned());
    state.focus = FocusPane::Sidebar;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("kchat.infomaniak.com"));
    assert!(out.contains("[Esc]"));
    assert!(out.contains("[Ctrl+K]"));
    assert!(out.contains("[Ctrl+C]"));
    assert!(out.contains("[↑/↓]"));
    assert!(!out.contains("[Shift+↵]"));
    Ok(())
}

#[test]
fn help_and_quick_switcher_modals_render_cleanly_on_80x24() -> Result<(), Box<dyn std::error::Error>>
{
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    state.overlay = Overlay::Help;
    let help_out = render_to_string(&state, 80, 24)?;
    assert!(help_out.contains("/join"));
    assert!(help_out.contains("Ctrl+K"));

    state.overlay = Overlay::QuickSwitcher(QuickSwitcherState {
        query: "gen".to_owned(),
        selected: 0,
    });
    let sw_out = render_to_string(&state, 80, 24)?;
    assert!(sw_out.contains("Quick Switcher"));
    assert!(sw_out.contains("General"));
    Ok(())
}

#[test]
fn messages_focus_highlights_header_rule() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.posts = vec![make_post(1, ch_id, "hello", 1_765_026_000_000)?];
    state.posts_revision = 2;

    state.focus = FocusPane::Messages;
    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains('━'));
    Ok(())
}

#[test]
fn top_stream_divider_shows_loading_older_and_plan_limit_when_exhausted()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.posts = vec![make_post(1, ch_id, "hello", 1_765_026_000_000)?];

    state.has_limitation = true;
    state.pagination = PaginationState::Loading;
    state.posts_revision = 2;
    let loading_out = render_to_string(&state, 80, 24)?;
    assert!(loading_out.contains("older") || loading_out.contains("précédents"));

    state.pagination = PaginationState::Exhausted;
    state.posts_revision = 3;
    let limit_out = render_to_string(&state, 80, 24)?;
    assert!(limit_out.contains("kSuite"));
    Ok(())
}
