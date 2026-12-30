//! Deterministic `TestBackend` rendering tests for the docked live Markdown composer preview.

use kerm_tui::{Theme, ThemePreset};
use uuid::Uuid;

use crate::{
    state::{FocusPane, Overlay},
    test_helpers::{ready_general_state, render_app_to_string, test_post},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn main_composer_preview_renders_markdown_across_sizes_and_themes() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();
    state.focus = FocusPane::Composer;
    state.composer_preview = true;
    state.replace_composer_text(
        "Hello **bold** `code` @alice [docs](https://example.com)\n- item one",
    );

    let themes = [
        ("kerm-dark", Theme::from_preset(ThemePreset::Kerm)),
        ("kerm-light", Theme::from_preset(ThemePreset::KermLight)),
        ("monochrome", Theme::monochrome()),
    ];

    for (label, theme) in themes {
        state.theme = theme;
        for (w, h) in [(80, 24), (120, 36)] {
            let out = render_app_to_string(&state, w, h)?;
            assert!(
                out.contains("Preview"),
                "missing preview header for {label} at {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("Ctrl+Alt+P"),
                "missing preview toggle keycap for {label} at {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("bold") && out.contains("code") && out.contains("@alice"),
                "missing rendered markdown content for {label} at {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("item one"),
                "missing rendered list item for {label} at {w}x{h}:\n{out}"
            );
        }
    }
    Ok(())
}

#[test]
fn main_composer_preview_shows_placeholder_when_empty() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();
    state.focus = FocusPane::Composer;
    state.composer_preview = true;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("Preview — type Markdown below…"),
            "missing empty placeholder at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn main_composer_preview_clamps_overflow_and_keeps_latest_lines_visible() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();
    state.focus = FocusPane::Composer;
    state.composer_preview = true;
    let draft = (1..=8)
        .map(|i| format!("Line number {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    state.replace_composer_text(&draft);

    // At 80x24, content is capped to 3 rows -> 5 lines hidden above, latest lines visible.
    let out_80 = render_app_to_string(&state, 80, 24)?;
    assert!(
        out_80.contains("↑ +5"),
        "expected ↑ +5 truncation hint at 80x24:\n{out_80}"
    );
    assert!(
        out_80.contains("Line number 8") && out_80.contains("Line number 6"),
        "expected latest lines visible at 80x24:\n{out_80}"
    );

    // At 120x36, content is capped to 5 rows -> 3 lines hidden above, latest lines visible.
    let out_120 = render_app_to_string(&state, 120, 36)?;
    assert!(
        out_120.contains("↑ +3"),
        "expected ↑ +3 truncation hint at 120x36:\n{out_120}"
    );
    assert!(
        out_120.contains("Line number 8") && out_120.contains("Line number 4"),
        "expected latest lines visible at 120x36:\n{out_120}"
    );
    Ok(())
}

#[test]
fn thread_composer_preview_renders_in_wide_split_and_narrow_thread_only() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = ready_general_state();
    let root = test_post(
        Uuid::from_u128(201),
        ch_id,
        Uuid::from_u128(10),
        "root post",
    );
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer_preview = true;
    }
    state.replace_thread_composer_text("Thread **preview** `ok`");

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("Preview"),
            "missing thread preview header at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("preview") && out.contains("ok"),
            "missing thread rendered markdown at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn help_modal_displays_composer_formatting_and_preview_shortcuts() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();
    state.open_overlay(Overlay::Help);

    let out = crate::test_helpers::render_full_help_modal(&mut state, 120, 36)?;
    assert!(
        out.contains("Ctrl+B/I")
            && out.contains("Ctrl+Shift+X")
            && out.contains("Ctrl+Alt+K/C")
            && out.contains("Ctrl+Alt+P"),
        "expected composer formatting & preview shortcuts in /help modal:\n{out}"
    );
    assert!(
        out.contains("Bold · Italic · Strikethrough") && out.contains("Toggle Markdown preview"),
        "expected composer formatting labels in /help modal:\n{out}"
    );
    Ok(())
}
