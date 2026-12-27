//! Deterministic `TestBackend` render tests for `Overlay::RemindPicker` and `[m] Remind` hint.

use kerm_chat_api::models::post::Post;
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, FocusPane, Overlay, RemindPickerFocus, RemindPickerState},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn render_text(state: &AppState, width: u16, height: u16) -> TestResult<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok(out)
}

#[test]
fn remind_picker_renders_cleanly_at_80x24_and_120x36_when_custom_enabled() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);
    let mut modal = RemindPickerState::open(
        Uuid::from_u128(1),
        "Alice: Deploy v0.2 tomorrow".to_owned(),
        true,
        &state.theme,
    );
    modal.error = Some("Invalid time format.".to_owned());
    modal.focus = RemindPickerFocus::Custom;
    modal.configure_input(&state.theme);
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("Remind me"), "{w}x{h} missing title:\n{out}");
        assert!(
            out.contains("Alice: Deploy v0.2 tomorrow"),
            "{w}x{h} missing preview:\n{out}"
        );
        assert!(
            out.contains("In 30 minutes"),
            "{w}x{h} missing 30m preset:\n{out}"
        );
        assert!(
            out.contains("Next Monday"),
            "{w}x{h} missing Monday preset:\n{out}"
        );
        assert!(
            out.contains("Custom date & time"),
            "{w}x{h} missing custom label:\n{out}"
        );
        assert!(
            out.contains("Invalid time format."),
            "{w}x{h} missing inline error:\n{out}"
        );
        assert!(
            out.contains("Tab Custom"),
            "{w}x{h} missing Tab Custom footer keycap:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn remind_picker_renders_paid_plan_badge_and_omits_tab_when_custom_disabled() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);
    let modal = RemindPickerState::open(
        Uuid::from_u128(2),
        "Bob: Check metrics".to_owned(),
        false,
        &state.theme,
    );
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("Remind me"), "{w}x{h} missing title:\n{out}");
        assert!(
            out.contains("In 30 minutes"),
            "{w}x{h} missing preset:\n{out}"
        );
        assert!(
            out.contains("[Paid plan]"),
            "{w}x{h} missing paid plan badge:\n{out}"
        );
        assert!(
            out.contains("paid kSuite plan"),
            "{w}x{h} missing paid plan note:\n{out}"
        );
        assert!(
            !out.contains("Tab Custom"),
            "{w}x{h} must omit Tab Custom when disabled:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn remind_picker_renders_submitting_spinner_when_custom_disabled() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);
    let mut modal = RemindPickerState::open(
        Uuid::from_u128(3),
        "Bob: Check metrics".to_owned(),
        false,
        &state.theme,
    );
    modal.submitting = true;
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(
            out.contains("Setting reminder"),
            "{w}x{h} missing submitting indicator when custom_enabled == false:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn remind_picker_french_paid_plan_note_fits_without_truncation_at_80x24() -> TestResult {
    let _locale = TestLocaleGuard::set("fr");
    let mut state = AppState::new(ThemePreset::Charm);
    let modal = RemindPickerState::open(
        Uuid::from_u128(4),
        "Bob: Vérifier les métriques".to_owned(),
        false,
        &state.theme,
    );
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));

    let out = render_text(&state, 80, 24)?;
    assert!(
        out.contains("[Offre payante]"),
        "80x24 missing French paid plan badge:\n{out}"
    );
    assert!(
        out.contains("Date personnalisée réservée aux offres kSuite payantes."),
        "80x24 French paid plan note truncated or missing:\n{out}"
    );
    Ok(())
}

#[test]
fn help_bar_shows_remind_hint_only_for_non_ephemeral_posts() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);
    let ch_id = Uuid::from_u128(10);
    state.active_channel_id = Some(ch_id);
    state.focus = FocusPane::Messages;

    let normal: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(11),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(12),
        "message": "Hello team",
        "create_at": 1_700_000_000_000_u64
    }))?;
    let normal_id = normal.id;
    let ephemeral: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(13),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(12),
        "message": "Private bot reply",
        "create_at": 1_700_000_000_001_u64,
        "type": "system_ephemeral"
    }))?;
    let ephemeral_id = ephemeral.id;

    state.stream.buffer.posts.push(normal);
    state.stream.buffer.posts.push(ephemeral);

    state.stream.selected_post_id = Some(normal_id);
    let normal_out = render_text(&state, 120, 30)?;
    assert!(
        normal_out.contains("Remind"),
        "expected Remind hint on normal post:\n{normal_out}"
    );

    state.stream.selected_post_id = Some(ephemeral_id);
    let eph_out = render_text(&state, 120, 30)?;
    assert!(
        !eph_out.contains("Remind"),
        "must NOT show Remind hint on ephemeral post:\n{eph_out}"
    );
    Ok(())
}
