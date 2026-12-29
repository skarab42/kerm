//! Deterministic `TestBackend` render tests for `Overlay::PinnedPosts` (`/pins`, `Alt+p`).

use kerm_chat_api::models::{post::Post, user::User};
use kerm_tui::{Theme, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, Overlay, PinnedModalState},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const CH_ID: Uuid = Uuid::from_u128(10);
const AUTHOR_ID: Uuid = Uuid::from_u128(20);

fn snapshot(state: &AppState, size: (u16, u16)) -> TestResult<String> {
    let (w, h) = size;
    let mut term = Terminal::new(TestBackend::new(w, h))?;
    term.draw(|f| draw(f, state))?;
    let grid = term.backend().buffer();
    let mut out = String::new();
    for y in 0..h {
        if y > 0 {
            out.push('\n');
        }
        for x in 0..w {
            out.push_str(grid[(x, y)].symbol());
        }
    }
    Ok(out)
}

fn populated_state(monochrome: bool) -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    if monochrome {
        state.theme = Theme::monochrome();
    }
    let root_id = Uuid::from_u128(30);
    state.users.insert(
        AUTHOR_ID,
        serde_json::from_value::<User>(json!({
            "id": AUTHOR_ID, "username": "alice", "first_name": "Alice", "last_name": "Smith"
        }))?,
    );
    let root: Post = serde_json::from_value(json!({
        "id": root_id, "channel_id": CH_ID, "user_id": AUTHOR_ID,
        "message": "Release checklist 🚀", "create_at": 1_797_757_200_000_u64, "is_pinned": true
    }))?;
    let reply: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(31), "channel_id": CH_ID, "user_id": AUTHOR_ID, "root_id": root_id,
        "message": "Confirmed in staging", "create_at": 1_797_760_800_000_u64, "is_pinned": true
    }))?;
    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
        channel_id: CH_ID,
        channel_label: "#General".to_owned(),
        loading: false,
        posts: vec![reply, root],
        selected: 0,
        error: None,
        request_id: 1,
    })));
    Ok(state)
}

#[test]
fn pinned_modal_renders_loading_empty_and_error_states_at_80x24_and_120x36() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);

    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState::loading(
        CH_ID,
        "#General".to_owned(),
        1,
    ))));
    for size in [(80, 24), (120, 36)] {
        let out = snapshot(&state, size)?;
        assert!(
            out.contains("Pinned Posts — #General")
                && !out.contains("(0)")
                && out.contains("Loading pinned posts"),
            "{size:?}:\n{out}"
        );
    }

    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
        channel_id: CH_ID,
        channel_label: "#General".to_owned(),
        loading: false,
        posts: Vec::new(),
        selected: 0,
        error: None,
        request_id: 1,
    })));
    for size in [(80, 24), (120, 36)] {
        let out = snapshot(&state, size)?;
        assert!(
            out.contains("Pinned Posts — #General (0)")
                && out.contains("No pinned posts in this channel"),
            "{size:?}:\n{out}"
        );
    }

    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
        channel_id: CH_ID,
        channel_label: "#General".to_owned(),
        loading: false,
        posts: Vec::new(),
        selected: 0,
        error: Some("Server returned HTTP 500.".to_owned()),
        request_id: 1,
    })));
    for size in [(80, 24), (120, 36)] {
        assert!(snapshot(&state, size)?.contains("Server returned HTTP 500."));
    }
    Ok(())
}

#[test]
fn pinned_modal_renders_populated_rows_thread_cue_and_monochrome_no_color() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    for monochrome in [false, true] {
        let state = populated_state(monochrome)?;
        for size in [(80, 24), (120, 36)] {
            let out = snapshot(&state, size)?;
            for expected in [
                "Pinned Posts — #General (2)",
                "alice",
                "↳",
                "Confirmed in staging",
                "Release checklist 🚀",
                "↵/g Jump",
                "P/d Unpin",
                "↑/↓ Navigate",
                "Esc Close",
            ] {
                assert!(
                    out.contains(expected),
                    "mono={monochrome} {size:?} missing {expected}:\n{out}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn pinned_modal_french_locale_fits_cleanly_at_80x24_and_120x36() -> TestResult {
    let _locale = TestLocaleGuard::set("fr");
    let state = populated_state(false)?;
    for size in [(80, 24), (120, 36)] {
        let out = snapshot(&state, size)?;
        for expected in [
            "Messages épinglés — #General (2)",
            "↵/g Aller",
            "P/d Désépingler",
            "↑/↓ Naviguer",
            "Esc Fermer",
        ] {
            assert!(
                out.contains(expected),
                "fr {size:?} missing {expected}:\n{out}"
            );
        }
    }

    let mut empty_state = AppState::new(ThemePreset::Kerm);
    empty_state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
        channel_id: CH_ID,
        channel_label: "#General".to_owned(),
        loading: false,
        posts: Vec::new(),
        selected: 0,
        error: None,
        request_id: 1,
    })));
    assert!(snapshot(&empty_state, (80, 24))?.contains("Aucun message épinglé dans ce canal"));
    Ok(())
}

#[test]
fn help_modal_includes_alt_p_and_slash_pins_at_80x24_in_en_and_fr() -> TestResult {
    for (locale, expected_views) in [("en", "Threads"), ("fr", "Fils")] {
        let _guard = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.open_overlay(Overlay::Help);
        let out = crate::test_helpers::render_full_help_modal(&mut state, 80, 24)?;
        assert!(out.contains("Alt+p"), "{locale} help missing Alt+p:\n{out}");
        assert!(out.contains("/pins"), "{locale} help missing /pins:\n{out}");
        assert!(
            out.contains(expected_views),
            "{locale} help missing {expected_views}:\n{out}"
        );
        assert!(
            !out.contains("help_modal."),
            "{locale} help leaked i18n key:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn pinned_modal_footer_omits_bare_g_in_vim_preset_and_keeps_it_in_default() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = populated_state(false)?;

    let default_out = snapshot(&state, (120, 36))?;
    assert!(
        default_out.contains("↵/g Jump"),
        "default footer should show ↵/g Jump:\n{default_out}"
    );

    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    let vim_out = snapshot(&state, (120, 36))?;
    assert!(
        vim_out.contains("↵ Jump"),
        "vim footer should show ↵ Jump:\n{vim_out}"
    );
    assert!(
        !vim_out.contains("↵/g"),
        "vim footer must not advertise ↵/g:\n{vim_out}"
    );
    Ok(())
}
