//! Deterministic `TestBackend` tests for the multi-section `kerm-chat` `/help` modal.

use kerm_tui::{KeymapFile, KeymapPreset, ThemePreset};

use crate::{
    i18n::TestLocaleGuard,
    keymap::ChatKeymap,
    state::{AppState, Overlay},
    test_helpers::render_full_help_modal,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn help_modal_renders_all_six_sections_in_default_and_vim_at_120x36_and_80x24() -> TestResult {
    for (locale, expected_headings) in [
        (
            "en",
            [
                "GLOBAL & NAVIGATION",
                "SIDEBAR",
                "MESSAGES",
                "COMPOSER",
                "THREADS & DRAFTS",
                "SLASH COMMANDS",
            ],
        ),
        (
            "fr",
            [
                "GLOBAL & NAVIGATION",
                "BARRE LATÉRALE",
                "MESSAGES",
                "ZONE DE SAISIE",
                "FILS & BROUILLONS",
                "COMMANDES SLASH",
            ],
        ),
    ] {
        let _guard = TestLocaleGuard::set(locale);
        for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
            for (width, height) in [(120, 36), (80, 24)] {
                let mut state = AppState::new(ThemePreset::Kerm);
                state.apply_keymap(preset);
                state.open_overlay(Overlay::Help);

                let full = render_full_help_modal(&mut state, width, height)?;
                assert!(
                    !full.contains("help_modal."),
                    "untranslated key in {locale}/{preset:?}/{width}x{height}:\n{full}"
                );
                for heading in expected_headings {
                    assert!(
                        full.contains(heading),
                        "missing heading {heading} in {locale}/{preset:?}/{width}x{height}:\n{full}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn help_modal_omits_unbound_actions_in_default_and_shows_them_in_vim() -> TestResult {
    let _guard = TestLocaleGuard::set("en");

    let mut default_state = AppState::new(ThemePreset::Kerm);
    default_state.apply_keymap(KeymapPreset::Default);
    default_state.open_overlay(Overlay::Help);
    let default_full = render_full_help_modal(&mut default_state, 120, 36)?;
    assert!(
        !default_full.contains("Scroll half-page up / down"),
        "default preset must omit unbound half-page row:\n{default_full}"
    );
    assert!(
        !default_full.contains("Search workspace\n")
            && !default_full.contains("/                  Search workspace"),
        "default preset must omit unbound SearchLocal rows:\n{default_full}"
    );
    assert!(default_full.contains("Alt+↑/↓"));
    assert!(default_full.contains("Alt+Shift+↑/↓"));
    assert!(default_full.contains("Shift+↑/↓"));
    assert!(default_full.contains("Shift+←/→"));
    assert!(default_full.contains("Alt+Shift+7/8/9"));
    assert!(default_full.contains("Ctrl+Shift+X"));
    assert!(default_full.contains("Alt+Shift+S"));

    let mut vim_state = AppState::new(ThemePreset::Kerm);
    vim_state.apply_keymap(KeymapPreset::Vim);
    vim_state.open_overlay(Overlay::Help);
    let vim_full = render_full_help_modal(&mut vim_state, 120, 36)?;
    assert!(
        vim_full.contains("Ctrl+U/D") && vim_full.contains("Scroll half-page up / down"),
        "vim preset must show half-page bindings:\n{vim_full}"
    );
    assert!(
        vim_full.contains("g g/G")
            && vim_full.contains("Alt+k/j")
            && vim_full.contains("Alt+Shift+K/J"),
        "vim preset must show vim nav bindings:\n{vim_full}"
    );
    assert!(
        vim_full.contains("K/J") && vim_full.contains("H/L") && vim_full.contains("g f"),
        "vim preset must show vim sidebar/messages bindings:\n{vim_full}"
    );
    assert!(
        vim_full.contains("/                  Search workspace"),
        "vim preset must show SearchLocal row:\n{vim_full}"
    );
    Ok(())
}

#[test]
fn help_modal_reflects_custom_overrides_and_omits_custom_unbindings() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let custom = ChatKeymap::load(
        KeymapPreset::Default,
        &KeymapFile::parse_toml(
            "[common.nav]\nhalf_page_up = [\"Alt+PageUp\"]\nhalf_page_down = [\"Alt+PageDown\"]\n\
             [chat.global]\nquick_switcher = [\"Ctrl+P\"]\n\
             [chat.composer]\ntoggle_markdown_preview = []\n\
             [chat.sidebar]\ntoggle_section = []\n",
        ),
    );
    let mut state = AppState::new(ThemePreset::Kerm);
    state.keymap = custom;
    state.open_overlay(Overlay::Help);

    let full = render_full_help_modal(&mut state, 80, 24)?;
    assert!(
        full.contains("Ctrl+P"),
        "expected overridden quick_switcher Ctrl+P:\n{full}"
    );
    assert!(
        full.contains("Alt+PgUp/PgDn") && full.contains("Scroll half-page up / down"),
        "expected custom half-page row:\n{full}"
    );
    assert!(
        !full.contains("Toggle Markdown preview"),
        "unbound toggle_markdown_preview should be omitted:\n{full}"
    );
    assert!(
        !full.contains("Collapse or expand section"),
        "unbound toggle_section should be omitted:\n{full}"
    );
    Ok(())
}
