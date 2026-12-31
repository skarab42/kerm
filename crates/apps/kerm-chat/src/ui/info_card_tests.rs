//! Deterministic `TestBackend` render, keyboard, mouse, and help-bar tests for `post.props.card`
//! RHS Info Cards (`ℹ Info` badge, `C` action, and `Overlay::InfoCard` modal).

use std::fmt::Write as _;

use kerm_chat_api::models::{
    channel::Channel,
    post::{EPHEMERAL_POST_TYPE, Post},
    user::User,
};
use kerm_tui::{
    KeymapPreset, Theme,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use serde_json::json;
use uuid::Uuid;

use super::{
    linked_markdown::RenderedLines,
    message_item::{PostRenderOptions, append_post_lines},
};
use crate::{
    action::{Action, Effect, MediaEffect, params::CopyKind, reduce},
    format::format_scheduled_timestamp,
    keymap::ChatKeymap,
    state::{AppState, FocusPane, Overlay},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn shift_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::SHIFT)
}

fn ctrl_key(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)
}

fn make_post(
    id: u128,
    channel_id: Uuid,
    message: &str,
    props: &serde_json::Value,
    kind: Option<&str>,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(50),
        "type": kind,
        "message": message,
        "create_at": 1_765_026_000_000_u64,
        "props": props,
    }))
}

fn setup_card_state(posts: Vec<Post>) -> Result<AppState, serde_json::Error> {
    let (mut state, ch_id) = ready_general_state();
    let author: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(50),
        "user_id": 50,
        "username": "alice"
    }))?;
    state.users.insert(author.id, author);
    state.active_channel_id = Some(ch_id);
    state.stream.selected_post_id = posts.first().map(|p| p.id);
    state.stream.buffer.posts = posts;
    state.stream.posts_revision = 1;
    state.focus = FocusPane::Messages;
    Ok(state)
}

fn render_grouped_post_text(post: &Post, state: &AppState) -> String {
    let mut grouped = RenderedLines::default();
    let opts = PostRenderOptions {
        grouped: true,
        selected: false,
        max_width: 80,
        compact_viewport: false,
        show_reply_badge: false,
        scroll_x: 0,
        transcript_expanded: false,
    };
    append_post_lines(&mut grouped, post, opts, state);
    grouped
        .lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
        .collect()
}

#[test]
fn info_card_badge_renders_in_header_grouped_and_empty_message_posts() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let post = make_post(
        1,
        ch_id,
        "Deployment completed.",
        &json!({ "card": "## Summary\nAll checks passed." }),
        None,
    )?;
    let empty_msg_post = make_post(
        2,
        ch_id,
        "   ",
        &json!({ "card": "## Only Card\nNo body." }),
        None,
    )?;
    let plain_post = make_post(3, ch_id, "No card here.", &json!({}), None)?;

    let state = setup_card_state(vec![post, empty_msg_post.clone(), plain_post])?;
    let rendered = render_app_to_string(&state, 100, 28)?;
    assert!(
        rendered.contains("ℹ Info"),
        "expected header info badge:\n{rendered}"
    );
    assert!(rendered.contains("Deployment completed."));

    let grouped_text = render_grouped_post_text(&empty_msg_post, &state);
    assert!(
        grouped_text.contains("ℹ Info"),
        "grouped empty-message post must still show Info badge: {grouped_text:?}"
    );
    Ok(())
}

#[test]
fn opening_info_card_from_channel_and_thread_and_empty_notice() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let with_card = make_post(
        10,
        ch_id,
        "Alert fired",
        &json!({
            "from_webhook": "true",
            "override_username": "Grafana\x1b[31mBot",
            "card": "# Alert Details\n\nCPU > 95%"
        }),
        None,
    )?;
    let without_card = make_post(11, ch_id, "Plain text", &json!({}), None)?;
    let mut state = setup_card_state(vec![with_card.clone(), without_card.clone()])?;

    // Post without card -> localized info notice, no modal.
    state.stream.selected_post_id = Some(without_card.id);
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.text.as_str()),
        Some("Selected message has no info card.")
    );

    // Post with card -> opens Overlay::InfoCard with sanitized override_username.
    state.stream.selected_post_id = Some(with_card.id);
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    assert_eq!(effects, Vec::new());
    let Overlay::InfoCard(card) = &state.overlay else {
        return Err("expected Overlay::InfoCard".into());
    };
    assert_eq!(card.post_id, with_card.id);
    assert_eq!(card.author, "GrafanaBot");
    assert_eq!(card.raw_markdown, "# Alert Details\n\nCPU > 95%");

    // Pressing C again toggles closed.
    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    assert_eq!(state.overlay, Overlay::None);

    // Opening from ThreadMessages pane works identically.
    state.open_thread(ch_id, with_card.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(with_card.id);
    }
    state.focus = FocusPane::ThreadMessages;
    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    assert!(matches!(state.overlay, Overlay::InfoCard(_)));
    Ok(())
}

#[test]
fn info_card_allowed_in_preview_mode_and_on_ephemeral_posts() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let eph = make_post(
        20,
        ch_id,
        "Only visible to you",
        &json!({ "card": "Ephemeral **details**" }),
        Some(EPHEMERAL_POST_TYPE),
    )?;
    let mut state = setup_card_state(vec![eph])?;
    let preview_ch: Channel = serde_json::from_value(json!({
        "id": ch_id,
        "name": "public-preview",
        "display_name": "Public Preview",
        "type": "O"
    }))?;
    state.preview_channel = Some(preview_ch);

    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    assert!(
        matches!(state.overlay, Overlay::InfoCard(_)),
        "read-only info card must open in preview mode and on ephemeral posts"
    );
    Ok(())
}

#[test]
fn renders_info_card_modal_at_80x24_120x36_and_no_color_with_code_line_numbers() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let raw_md = "## Runbook\n\n```rust\nlet x = 1;\nlet y = 2;\n```\n\nCheck metrics.";
    let post = make_post(30, ch_id, "See card", &json!({ "card": raw_md }), None)?;
    let mut state = setup_card_state(vec![post.clone()])?;
    state.code_line_numbers = true;
    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));

    let expected_ts = format_scheduled_timestamp(post.create_at);
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("Post Info — alice"),
            "missing title at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains(&expected_ts),
            "missing timestamp at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("Runbook"),
            "missing heading at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("let x = 1;"),
            "missing code block at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("Copy") && out.contains("Close"),
            "missing footer hints at {w}x{h}:\n{out}"
        );
    }

    // NO_COLOR / monochrome fallback renders cleanly without panicking.
    state.theme = Theme::monochrome();
    let mono = render_app_to_string(&state, 80, 24)?;
    assert!(mono.contains("Post Info — alice"));
    assert!(mono.contains("Runbook"));
    Ok(())
}

fn long_card_markdown() -> Result<String, std::fmt::Error> {
    let long_code = "let very_long_identifier_for_horizontal_scrolling = \"0123456789abcdef0123456789abcdef0123456789abcdef\";";
    let mut raw_md = format!("```rust\n{long_code}\n```\n\n");
    for i in 1..=40 {
        writeln!(raw_md, "Paragraph line {i}\n")?;
    }
    Ok(raw_md)
}

#[test]
fn info_card_keyboard_scroll_pan_copy_and_close_work() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let raw_md = long_card_markdown()?;
    let post = make_post(40, ch_id, "Long card", &json!({ "card": raw_md }), None)?;
    let mut state = setup_card_state(vec![post])?;
    state.keymap = ChatKeymap::from_preset(KeymapPreset::Vim);

    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    let first_frame = render_app_to_string(&state, 80, 24)?;
    assert!(
        first_frame.contains('◂') && first_frame.contains('▸') && first_frame.contains("Pan"),
        "expected horizontal scrollbar and Pan hint:\n{first_frame}"
    );

    reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll == 1));
    reduce(&mut state, Action::Key(ctrl_key('d')));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll == 6));
    reduce(&mut state, Action::Key(key(KeyCode::Char('G'))));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll > 6));
    reduce(&mut state, Action::Key(key(KeyCode::Home)));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll == 0));

    reduce(&mut state, Action::Key(key(KeyCode::Char('l'))));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll_x > 0));
    reduce(&mut state, Action::Key(shift_key(KeyCode::Right)));
    let scrolled_x = match &state.overlay {
        Overlay::InfoCard(c) => c.scroll_x,
        _ => return Err("expected InfoCard".into()),
    };
    assert!(scrolled_x >= 12);
    reduce(&mut state, Action::Key(key(KeyCode::Char('h'))));
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll_x < scrolled_x));

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('y'))));
    assert_eq!(
        effects,
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: raw_md,
            kind: CopyKind::InfoCard,
        })]
    );
    reduce(&mut state, Action::Key(key(KeyCode::Char('q'))));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn info_card_mouse_wheel_and_outside_click_work() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let post = make_post(
        41,
        ch_id,
        "Long card",
        &json!({ "card": long_card_markdown()? }),
        None,
    )?;
    let mut state = setup_card_state(vec![post])?;

    reduce(&mut state, Action::Key(key(KeyCode::Char('C'))));
    let _ = render_app_to_string(&state, 80, 24)?;
    let inside = state.layout.get().overlay_modal;
    let center_x = inside.x + inside.width / 2;
    let center_y = inside.y + inside.height / 2;

    reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: center_x,
            row: center_y,
            modifiers: Modifiers::NONE,
        }),
    );
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll == 3));

    reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: center_x,
            row: center_y,
            modifiers: Modifiers::SHIFT,
        }),
    );
    assert!(matches!(&state.overlay, Overlay::InfoCard(c) if c.scroll_x > 0));

    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: 0,
        modifiers: Modifiers::NONE,
    };
    reduce(&mut state, Action::Mouse(click_outside));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn contextual_help_bar_and_help_modal_surface_info_card_action() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let with_card = make_post(50, ch_id, "Card post", &json!({ "card": "Hello" }), None)?;
    let plain = make_post(51, ch_id, "Plain post", &json!({}), None)?;
    let mut state = setup_card_state(vec![with_card.clone(), plain.clone()])?;

    // With card selected -> help bar shows `C Info`.
    state.stream.selected_post_id = Some(with_card.id);
    let out_with = render_app_to_string(&state, 140, 24)?;
    let bottom_with = out_with.lines().last().unwrap_or_default();
    assert!(
        bottom_with.contains("C Info"),
        "expected `C Info` in help bar: {bottom_with}"
    );

    // Without card selected -> help bar omits `C Info`.
    state.stream.selected_post_id = Some(plain.id);
    let out_plain = render_app_to_string(&state, 140, 24)?;
    let bottom_plain = out_plain.lines().last().unwrap_or_default();
    assert!(
        !bottom_plain.contains("C Info"),
        "unexpected `C Info` in help bar: {bottom_plain}"
    );

    // `/help` modal includes `View post info card`.
    state.open_overlay(Overlay::Help);
    state.help_scroll = 18;
    let help_out = render_app_to_string(&state, 100, 36)?;
    assert!(
        help_out.contains("View post info card"),
        "expected `View post info card` in /help modal:\n{help_out}"
    );
    Ok(())
}
