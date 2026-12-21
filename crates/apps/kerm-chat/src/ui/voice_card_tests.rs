//! Deterministic `TestBackend` render tests for inline voice message cards,
//! expand/collapse states, `NO_COLOR` mode, thread panel, and contextual help bar hints.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    post::{Post, VOICE_POST_TYPE},
    user::User,
};
use kerm_chat_core::messages::VOICE_TRANSCRIPT_COLLAPSE_CHARS;
use kerm_tui::{Theme, ThemePreset};
use ratatui::style::Color;
use serde_json::json;
use uuid::Uuid;

use super::{linked_markdown::RenderedLines, message_item::Gutter, voice_card::append_voice_card};
use crate::{
    action::{Action, reduce},
    state::{AppState, FocusPane},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn long_transcript() -> String {
    let mut parts: Vec<String> = (1..=55).map(|i| format!("word{i}")).collect();
    parts.push("TAIL_MARKER_END".to_owned());
    let joined = parts.join(" ");
    assert!(joined.chars().count() > VOICE_TRANSCRIPT_COLLAPSE_CHARS);
    joined
}

fn make_voice_post(
    id: u128,
    channel_id: Uuid,
    user_id: Uuid,
    transcript: Option<&str>,
    extra_file: bool,
) -> Result<Post, serde_json::Error> {
    let transcript_json = transcript.map_or(serde_json::Value::Null, |t| json!({ "text": t }));
    let mut files = vec![json!({
        "id": "v1",
        "name": "voice.ogg",
        "extension": "ogg",
        "size": 145_408,
        "mime_type": "audio/ogg",
        "duration": 42.2,
        "transcript": transcript_json,
    })];
    if extra_file {
        files.push(json!({
            "id": "f2",
            "name": "notes.pdf",
            "extension": "pdf",
            "size": 2048,
            "mime_type": "application/pdf",
        }));
    }
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": user_id,
        "type": VOICE_POST_TYPE,
        "message": "",
        "create_at": 1_765_026_000_000_u64,
        "metadata": { "files": files }
    }))
}

fn setup_voice_state(posts: Vec<Post>) -> Result<AppState, serde_json::Error> {
    let (mut state, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let alice: User =
        serde_json::from_value(json!({ "id": alice_id, "user_id": 50, "username": "alice" }))?;
    state.users.insert(alice.id, alice);
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = posts;
    state.stream.posts_revision = 1;
    Ok(state)
}

#[test]
fn renders_pending_and_short_voice_cards_at_80x24_and_120x36() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let pending = make_voice_post(1, ch_id, alice_id, None, false)?;
    let short = make_voice_post(2, ch_id, alice_id, Some("Meet at 3pm in room B."), true)?;
    let state = setup_voice_state(vec![pending, short])?;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("▶ Voice message"),
            "missing header at {w}x{h}:\n{out}"
        );
        assert!(out.contains("0:42"), "missing duration at {w}x{h}:\n{out}");
        assert!(
            out.contains("⋯ Transcribing…"),
            "missing pending transcript at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("Meet at 3pm in room B."),
            "missing short transcript at {w}x{h}:\n{out}"
        );
        assert!(
            !out.contains("[file: voice.ogg]"),
            "primary voice file should not duplicate as generic file line:\n{out}"
        );
        assert!(
            out.contains("[file: notes.pdf]"),
            "extra non-voice attachment should still render:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn renders_collapsed_and_expanded_long_transcript_and_contextual_help_bar() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let long = make_voice_post(3, ch_id, alice_id, Some(&long_transcript()), false)?;
    let mut state = setup_voice_state(vec![long.clone()])?;
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(long.id);

    // Collapsed: shows preview + Show more [Space], hides tail, help bar shows Play and More.
    for (w, h) in [(80, 24), (120, 36)] {
        let collapsed = render_app_to_string(&state, w, h)?;
        assert!(
            collapsed.contains("▸ Show more [Space]"),
            "expected Show more at {w}x{h}:\n{collapsed}"
        );
        assert!(
            !collapsed.contains("TAIL_MARKER_END"),
            "tail should be hidden when collapsed at {w}x{h}:\n{collapsed}"
        );
    }
    let wide_collapsed = render_app_to_string(&state, 120, 36)?;
    assert!(
        wide_collapsed.contains("[o] Play"),
        "expected [o] Play in 120x36:\n{wide_collapsed}"
    );
    assert!(
        wide_collapsed.contains("Play") && wide_collapsed.contains("More"),
        "expected Play and More in contextual help bar:\n{wide_collapsed}"
    );

    // Expanded: shows full transcript including TAIL_MARKER_END + Show less [Space] + Less in help bar.
    state.stream.toggle_transcript_expanded(long.id);
    for (w, h) in [(80, 24), (120, 36)] {
        let expanded = render_app_to_string(&state, w, h)?;
        assert!(
            expanded.contains("TAIL_MARKER_END"),
            "expected tail when expanded at {w}x{h}:\n{expanded}"
        );
        assert!(
            expanded.contains("▾ Show less [Space]"),
            "expected Show less at {w}x{h}:\n{expanded}"
        );
    }
    let wide_expanded = render_app_to_string(&state, 120, 36)?;
    assert!(
        wide_expanded.contains("Less"),
        "expected Less in contextual help bar when expanded:\n{wide_expanded}"
    );
    Ok(())
}

#[test]
fn voice_card_sanitizes_ansi_and_respects_no_color_mode() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let evil = make_voice_post(
        4,
        ch_id,
        alice_id,
        Some("Hello \x1b[31mred\x1b[0m\x07\nSecond line"),
        false,
    )?;
    let mut state = AppState::new(ThemePreset::Charm);
    state.theme = Theme::monochrome();
    let mut rendered = RenderedLines::default();
    let gutter = Gutter {
        glyph: "  ▎ ",
        color: Color::Reset,
    };
    append_voice_card(&mut rendered, &evil, gutter, (60, false), &state);

    let full_text: String = rendered
        .lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
        .collect();
    assert!(full_text.contains("Hello red"));
    assert!(full_text.contains("Second line"));
    assert!(!full_text.contains('\x1b') && !full_text.contains('\x07'));
    assert!(rendered.lines.iter().all(|line| {
        line.spans
            .get(1)
            .is_some_and(|s| s.style.fg == Some(Color::Reset))
    }));
    Ok(())
}

#[test]
fn renders_voice_card_inside_thread_stream() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let root = make_voice_post(5, ch_id, alice_id, Some(&long_transcript()), false)?;
    let mut state = setup_voice_state(vec![root.clone()])?;
    let _ = state.open_thread(ch_id, root.clone());
    state.focus = FocusPane::ThreadMessages;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(root.id);
    }

    let collapsed = render_app_to_string(&state, 120, 36)?;
    assert!(
        collapsed.contains("▸ Show more [Space]"),
        "expected collapsed thread voice card:\n{collapsed}"
    );
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.toggle_transcript_expanded(root.id);
    }
    let expanded = render_app_to_string(&state, 120, 36)?;
    assert!(
        expanded.contains("TAIL_MARKER_END") && expanded.contains("▾ Show less [Space]"),
        "expected expanded thread voice card:\n{expanded}"
    );
    Ok(())
}

#[test]
fn expanding_long_voice_near_top_of_scrolled_stream_keeps_header_visible() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let voice = make_voice_post(10, ch_id, alice_id, Some(&long_transcript()), false)?;
    let mut posts = vec![voice.clone()];
    for i in 1..=20_u128 {
        posts.push(serde_json::from_value(json!({
            "id": Uuid::from_u128(100 + i),
            "channel_id": ch_id,
            "user_id": alice_id,
            "message": format!("later message {i}"),
            "create_at": 1_765_026_000_000_u64 + u64::try_from(i)? * 60_000,
        }))?);
    }
    let mut state = setup_voice_state(posts)?;
    state.focus = FocusPane::Messages;

    // Initial draw populates render_cache and layout; scroll to top so `voice` is at top of viewport.
    let _ = render_app_to_string(&state, 80, 24)?;
    state.stream.scroll_to_top();
    assert_eq!(state.stream.selected_post_id, Some(voice.id));
    let before = render_app_to_string(&state, 80, 24)?;
    assert!(
        before.contains("▶ Voice message") && before.contains("▸ Show more [Space]"),
        "expected collapsed voice header at top before toggle:\n{before}"
    );

    // Dispatch Space via reducer (deferred visibility flag), then re-render.
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)),
    );
    assert!(state.stream.is_transcript_expanded(voice.id));
    let after = render_app_to_string(&state, 80, 24)?;
    assert!(
        after.contains("▶ Voice message"),
        "voice header must remain visible after expanding near top of scrolled stream:\n{after}"
    );
    assert!(
        after.contains("TAIL_MARKER_END") && after.contains("▾ Show less [Space]"),
        "expanded transcript must be visible after toggle:\n{after}"
    );
    Ok(())
}

#[test]
fn renders_recording_and_combined_activity_indicators_in_channel_and_thread_slots() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let bob_id = Uuid::from_u128(51);
    let long_id = Uuid::from_u128(52);
    let root = make_voice_post(60, ch_id, alice_id, Some("Hello"), false)?;
    let mut state = setup_voice_state(vec![root.clone()])?;
    let bob: User =
        serde_json::from_value(json!({ "id": bob_id, "user_id": 51, "username": "bob" }))?;
    let long_user: User = serde_json::from_value(json!({
        "id": long_id,
        "user_id": 52,
        "username": "very_long_username_that_will_exceed_narrow_slot_width_easily\x1b[31m"
    }))?;
    state.users.insert(bob.id, bob);
    state.users.insert(long_user.id, long_user);

    // Channel recording alone.
    state.record_recording(ch_id, None, alice_id);
    let rec_only = render_app_to_string(&state, 80, 24)?;
    assert!(
        rec_only.contains("alice is recording..."),
        "expected recording indicator in channel slot:\n{rec_only}"
    );

    // Combined recording + typing in channel slot.
    state.record_typing(ch_id, None, bob_id);
    let combined = render_app_to_string(&state, 80, 24)?;
    assert!(
        combined.contains("alice is recording... · bob is typing..."),
        "expected combined recording + typing in channel slot:\n{combined}"
    );

    // Thread recording indicator in thread transient slot (split view at 120x36).
    let _ = state.open_thread(ch_id, root.clone());
    state.record_recording(ch_id, Some(root.id), bob_id);
    let thread_out = render_app_to_string(&state, 120, 36)?;
    assert!(
        thread_out.contains("bob is recording..."),
        "expected thread recording indicator:\n{thread_out}"
    );

    // Very long combined string with ANSI escapes sanitizes and truncates cleanly at 80x24.
    state.thread = None;
    state.typing.clear();
    state.record_recording(ch_id, None, long_id);
    state.record_typing(ch_id, None, alice_id);
    let truncated = render_app_to_string(&state, 80, 24)?;
    assert!(
        !truncated.contains('\x1b'),
        "ANSI escapes must be sanitized:\n{truncated}"
    );
    assert!(
        truncated.contains("very_long_username") && truncated.contains('…'),
        "long activity indicator must truncate cleanly with ellipsis at 80x24:\n{truncated}"
    );
    Ok(())
}
