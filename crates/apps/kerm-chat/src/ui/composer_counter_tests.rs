//! Deterministic `TestBackend` rendering tests for the live composer post length counter.

use uuid::Uuid;

use crate::{
    state::FocusPane,
    test_helpers::{ready_general_state, render_app_to_string, test_post},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn main_composer_counter_hidden_when_ok_and_visible_in_warning_and_exceeded() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();
    state.max_post_size = 1_000;
    state.focus = FocusPane::Composer;

    // Well below warning threshold -> counter hidden.
    state.replace_composer_text("hello world");
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            !out.contains("/1000"),
            "unexpected counter at {w}x{h}:\n{out}"
        );
    }

    // Slash command -> counter hidden even when long.
    state.replace_composer_text(&format!("/search {}", "a".repeat(600)));
    let out = render_app_to_string(&state, 80, 24)?;
    assert!(
        !out.contains("/1000"),
        "unexpected counter on slash cmd:\n{out}"
    );

    // Warning zone (500 chars remaining -> 500/1000).
    state.replace_composer_text(&"a".repeat(500));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("500/1000 (500 left)"),
            "missing warning counter at {w}x{h}:\n{out}"
        );
    }

    // Exceeded zone (1005 chars -> 1005/1000 (+5)).
    state.replace_composer_text(&"a".repeat(1_005));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("1005/1000 (+5)"),
            "missing exceeded counter at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn thread_composer_counter_hidden_when_ok_and_visible_in_warning_and_exceeded() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = ready_general_state();
    state.max_post_size = 1_000;
    let root = test_post(
        Uuid::from_u128(201),
        ch_id,
        Uuid::from_u128(10),
        "root post",
    );
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;

    // Ok -> hidden.
    state.replace_thread_composer_text("short reply");
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            !out.contains("/1000"),
            "unexpected thread counter at {w}x{h}:\n{out}"
        );
    }

    // Warning -> visible at 80x24 (narrow full-screen thread) and 120x36 (split thread).
    state.replace_thread_composer_text(&"b".repeat(600));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("600/1000"),
            "missing thread warning counter at {w}x{h}:\n{out}"
        );
    }

    // Exceeded -> visible at 80x24 and 120x36.
    state.replace_thread_composer_text(&"b".repeat(1_012));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("1012/1000 (+12)"),
            "missing thread exceeded counter at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}
