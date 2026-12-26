use std::fmt::Write as _;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_core::{InstallOrigin, ReleaseInfo};
use ratatui::style::{Color, Modifier};

use super::{
    UpdateModalLabels, UpdateModalLayout, UpdateModalOutcome, UpdateModalPhase, UpdateModalState,
    WhatsNewModalLabels, WhatsNewModalOutcome, WhatsNewModalState, handle_update_modal_key,
    handle_whats_new_modal_key, render_markdown_body, render_update_modal, render_whats_new_modal,
};
use crate::{
    CommonGlobalAction, CommonKeymap, DispatchOutcome, KeymapFile, KeymapPreset,
    STATIC_SPINNER_GLYPH, SpinnerFrame, Theme, ThemePreset,
    components::modal::tests::render_modal_test, spinner_glyph,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

const fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn default_update_labels() -> UpdateModalLabels<'static> {
    UpdateModalLabels {
        title: "Update",
        checking: "Checking for updates...",
        up_to_date: "Already up to date",
        available_header: "Update available",
        installing: "Installing update...",
        installed_notice: "Updated to v0.1.5 — restart kerm-chat to apply",
        managed_hint: "Managed via Homebrew — run: brew upgrade kerm",
        scroll: "Scroll",
        install: "Install",
        close: "Close",
    }
}

fn sample_release(body: &str) -> ReleaseInfo {
    ReleaseInfo {
        version: "0.1.5".to_owned(),
        tag_name: "v0.1.5".to_owned(),
        html_url: "https://github.com/skarab42/kerm/releases/tag/v0.1.5".to_owned(),
        body: body.to_owned(),
        asset_name: "kerm-chat-x86_64-unknown-linux-gnu.tar.xz".to_owned(),
        asset_url: "https://github.com/skarab42/kerm/releases/download/v0.1.5/archive.tar.xz"
            .to_owned(),
        checksum_url:
            "https://github.com/skarab42/kerm/releases/download/v0.1.5/archive.tar.xz.sha256"
                .to_owned(),
    }
}

fn long_markdown() -> String {
    let mut md = String::from("## Highlights\n\n");
    for i in 1..=25 {
        if writeln!(md, "- **Feature {i}**: Added `item_{i}` support").is_err() {
            unreachable!("writing to String is infallible");
        }
    }
    md
}

fn render_update(
    state: &UpdateModalState,
    spinner: SpinnerFrame,
    common: &CommonKeymap,
) -> Result<(String, UpdateModalLayout, Option<String>), std::convert::Infallible> {
    let theme = Theme::from_preset(ThemePreset::default());
    let labels = default_update_labels();
    render_modal_test(|frame, area| {
        let layout = render_update_modal(frame, area, (state, spinner), &labels, (&theme, common));
        (layout, layout.cancel_btn)
    })
}

fn press_update(
    state: &mut UpdateModalState,
    max_scroll: u16,
    common: &mut CommonKeymap,
    ev: KeyEvent,
) -> UpdateModalOutcome {
    handle_update_modal_key(state, max_scroll, common, &DispatchOutcome::Unmatched, ev)
}

#[test]
fn update_modal_renders_spinner_and_status_phases_at_80x24() -> Result<(), std::convert::Infallible>
{
    let common = CommonKeymap::from_preset(KeymapPreset::Default);

    let checking = UpdateModalState::checking();
    assert!(checking.is_busy());
    assert!(!checking.can_install());
    let (rendered, layout, cancel_slice) =
        render_update(&checking, SpinnerFrame::Animated(3), &common)?;
    assert!(rendered.contains(spinner_glyph(SpinnerFrame::Animated(3))));
    assert!(rendered.contains("Checking for updates..."));
    assert_eq!(cancel_slice.as_deref(), Some("[Esc] Close"));
    assert_eq!(layout.max_scroll, 0);

    let (rendered_static, _, _) = render_update(&checking, SpinnerFrame::Static, &common)?;
    assert!(rendered_static.contains(STATIC_SPINNER_GLYPH));
    assert!(rendered_static.contains("Checking for updates..."));

    let up_to_date = UpdateModalState {
        phase: UpdateModalPhase::UpToDate {
            current: "0.1.5".to_owned(),
        },
        scroll: 0,
    };
    assert!(!up_to_date.is_busy());
    let (rendered, _, _) = render_update(&up_to_date, SpinnerFrame::Animated(0), &common)?;
    assert!(rendered.contains("Already up to date"));
    assert!(rendered.contains("v0.1.5"));

    let installing = UpdateModalState {
        phase: UpdateModalPhase::Installing {
            target_version: "0.1.5".to_owned(),
        },
        scroll: 0,
    };
    assert!(installing.is_busy());
    let (rendered, _, _) = render_update(&installing, SpinnerFrame::Animated(5), &common)?;
    assert!(rendered.contains(spinner_glyph(SpinnerFrame::Animated(5))));
    assert!(rendered.contains("Installing update..."));
    assert!(rendered.contains("v0.1.5"));

    let (rendered_static_install, _, _) =
        render_update(&installing, SpinnerFrame::Static, &common)?;
    assert!(rendered_static_install.contains(STATIC_SPINNER_GLYPH));
    assert!(rendered_static_install.contains("Installing update..."));
    Ok(())
}

#[test]
fn update_modal_renders_installed_and_error_phases_at_80x24() -> Result<(), std::convert::Infallible>
{
    let common = CommonKeymap::from_preset(KeymapPreset::Default);

    let installed = UpdateModalState {
        phase: UpdateModalPhase::Installed {
            version: "0.1.5".to_owned(),
        },
        scroll: 0,
    };
    let (rendered, _, _) = render_update(&installed, SpinnerFrame::Animated(0), &common)?;
    assert!(rendered.contains("Updated to v0.1.5 — restart kerm-chat to apply"));

    let errored = UpdateModalState {
        phase: UpdateModalPhase::Error {
            message: "network timeout".to_owned(),
        },
        scroll: 0,
    };
    let (rendered, _, _) = render_update(&errored, SpinnerFrame::Animated(0), &common)?;
    assert!(rendered.contains("network timeout"));
    Ok(())
}

#[test]
fn update_modal_available_distinguishes_self_updatable_and_managed()
-> Result<(), std::convert::Infallible> {
    let common = CommonKeymap::from_preset(KeymapPreset::Default);

    let self_updatable = UpdateModalState {
        phase: UpdateModalPhase::Available {
            current: "0.1.4".to_owned(),
            release: Box::new(sample_release(&long_markdown())),
            origin: InstallOrigin::CargoDist,
        },
        scroll: 0,
    };
    assert!(self_updatable.can_install());
    let (rendered, layout, cancel_slice) =
        render_update(&self_updatable, SpinnerFrame::Animated(0), &common)?;
    assert!(rendered.contains("v0.1.4 → v0.1.5"));
    assert!(rendered.contains("Highlights"));
    assert!(rendered.contains("[↑/↓] Scroll"));
    assert!(rendered.contains("[↵] Install"));
    assert!(!rendered.contains("brew upgrade kerm"));
    assert!(layout.max_scroll > 0);
    assert_eq!(cancel_slice.as_deref(), Some("[Esc] Close"));

    let managed = UpdateModalState {
        phase: UpdateModalPhase::Available {
            current: "0.1.4".to_owned(),
            release: Box::new(sample_release("## Notes\n\n- Bug fixes")),
            origin: InstallOrigin::Homebrew,
        },
        scroll: 0,
    };
    assert!(!managed.can_install());
    let (rendered, _, _) = render_update(&managed, SpinnerFrame::Animated(0), &common)?;
    assert!(rendered.contains("v0.1.4 → v0.1.5"));
    assert!(rendered.contains("brew upgrade kerm"));
    assert!(!rendered.contains("[↵] Install"));
    Ok(())
}

#[test]
fn update_modal_vim_scrolling_clamps_and_supports_chords() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    let mut state = UpdateModalState {
        phase: UpdateModalPhase::Available {
            current: "0.1.4".to_owned(),
            release: Box::new(sample_release("notes")),
            origin: InstallOrigin::Standalone,
        },
        scroll: 0,
    };

    assert_eq!(
        press_update(&mut state, 20, &mut vim, key(KeyCode::Char('j'))),
        UpdateModalOutcome::Scroll(1)
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, key(KeyCode::Char('k'))),
        UpdateModalOutcome::Scroll(0)
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, ctrl('d')),
        UpdateModalOutcome::Scroll(3)
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, ctrl('u')),
        UpdateModalOutcome::Scroll(0)
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, key(KeyCode::Char('G'))),
        UpdateModalOutcome::Scroll(20)
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, key(KeyCode::Char('g'))),
        UpdateModalOutcome::Unhandled
    );
    assert_eq!(
        press_update(&mut state, 20, &mut vim, key(KeyCode::Char('g'))),
        UpdateModalOutcome::Scroll(0)
    );
    state.scroll_by(5, 20);
    assert_eq!(state.scroll, 5);
    state.scroll_by(-10, 20);
    assert_eq!(state.scroll, 0);
}

#[test]
fn update_modal_confirm_and_dismiss_outcomes_by_phase() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    let avail = |origin| UpdateModalPhase::Available {
        current: "0.1.4".to_owned(),
        release: Box::new(sample_release("notes")),
        origin,
    };
    let cases = [
        (
            avail(InstallOrigin::Standalone),
            UpdateModalOutcome::Install,
        ),
        (avail(InstallOrigin::Nix), UpdateModalOutcome::Unhandled),
        (UpdateModalPhase::Checking, UpdateModalOutcome::Unhandled),
        (
            UpdateModalPhase::Installing {
                target_version: "0.1.5".to_owned(),
            },
            UpdateModalOutcome::Unhandled,
        ),
        (
            UpdateModalPhase::UpToDate {
                current: "0.1.5".to_owned(),
            },
            UpdateModalOutcome::Close,
        ),
        (
            UpdateModalPhase::Installed {
                version: "0.1.5".to_owned(),
            },
            UpdateModalOutcome::Close,
        ),
        (
            UpdateModalPhase::Error {
                message: "boom".to_owned(),
            },
            UpdateModalOutcome::Close,
        ),
    ];

    for (phase, expected) in cases {
        let mut state = UpdateModalState { phase, scroll: 0 };
        assert_eq!(
            press_update(&mut state, 0, &mut vim, key(KeyCode::Enter)),
            expected
        );
    }
}

#[test]
fn update_modal_dismiss_always_closes_even_while_busy() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    let mut busy = UpdateModalState::checking();
    assert_eq!(
        handle_update_modal_key(
            &mut busy,
            0,
            &mut vim,
            &DispatchOutcome::Matched(CommonGlobalAction::Dismiss),
            key(KeyCode::Esc),
        ),
        UpdateModalOutcome::Close
    );
}

#[test]
fn whats_new_modal_renders_scrolls_and_closes_with_custom_keymap()
-> Result<(), std::convert::Infallible> {
    let theme = Theme::from_preset(ThemePreset::default());
    let custom_file = KeymapFile::parse_toml(
        "[common.global]\ndismiss = \"Ctrl+G\"\n[common.nav]\ncancel = []\n",
    );
    let mut custom = CommonKeymap::load(KeymapPreset::Default, &custom_file);
    let labels = WhatsNewModalLabels {
        title: "What's new in v0.1.5",
        scroll: "Scroll",
        close: "Close",
    };
    let mut state = WhatsNewModalState::new("0.1.5", long_markdown());

    let (rendered, layout, cancel_slice) = render_modal_test(|frame, area| {
        let layout = render_whats_new_modal(frame, area, &state, &labels, (&theme, &custom));
        (layout, layout.cancel_btn)
    })?;
    assert!(rendered.contains("What's new in v0.1.5"));
    assert!(rendered.contains("Highlights"));
    assert!(rendered.contains("Feature 1"));
    assert!(layout.max_scroll > 0);
    assert_eq!(cancel_slice.as_deref(), Some("[Ctrl+G] Close"));

    let max_s = layout.max_scroll;
    let unmatched = DispatchOutcome::Unmatched;
    assert_eq!(
        handle_whats_new_modal_key(
            &mut state,
            max_s,
            &mut custom,
            &unmatched,
            key(KeyCode::PageDown)
        ),
        WhatsNewModalOutcome::Scroll(6.min(max_s))
    );
    assert_eq!(
        handle_whats_new_modal_key(
            &mut state,
            max_s,
            &mut custom,
            &unmatched,
            key(KeyCode::Enter)
        ),
        WhatsNewModalOutcome::Close
    );
    let dismiss = DispatchOutcome::Matched(CommonGlobalAction::Dismiss);
    assert_eq!(
        handle_whats_new_modal_key(&mut state, max_s, &mut custom, &dismiss, ctrl('g')),
        WhatsNewModalOutcome::Close
    );
    Ok(())
}

#[test]
fn render_markdown_body_strips_colors_in_monochrome_and_sanitizes_control_chars() {
    let mono = Theme::monochrome();
    let text = render_markdown_body("# Title\n\n**Bold** \x1b[31mred\x1b[0m `code`", &mono, None);
    let flattened: String = text
        .lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(flattened.contains("Title"));
    assert!(flattened.contains("Bold"));
    assert!(!flattened.contains('\x1b'));
    let mut saw_bold = false;
    for line in &text.lines {
        assert!(line.style.fg.is_none() || line.style.fg == Some(Color::Reset));
        assert!(line.style.bg.is_none() || line.style.bg == Some(Color::Reset));
        for span in &line.spans {
            assert!(span.style.fg.is_none() || span.style.fg == Some(Color::Reset));
            assert!(span.style.bg.is_none() || span.style.bg == Some(Color::Reset));
            if span.style.add_modifier.contains(Modifier::BOLD) {
                saw_bold = true;
            }
        }
    }
    assert!(
        saw_bold,
        "expected monochrome mode to preserve BOLD modifier"
    );
}
