use ratatui::{Terminal, backend::TestBackend};
use termina::event::{KeyCode, KeyEvent, Modifiers};

use super::{
    NotifySettingsLabels, NotifySettingsOutcome, NotifySettingsState, NotifySettingsValues,
    format_notify_backend, handle_notify_settings_key, notify_item_at_row,
    render_notify_settings_modal,
};
use crate::{CommonKeymap, KeymapPreset, NotifyCapabilities, Theme, ThemePreset};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

#[test]
fn state_navigation_wraps_and_select_bounds_checks() {
    let mut state = NotifySettingsState::open(0);
    state.move_up();
    assert_eq!(state.selected, 6);
    state.move_down();
    assert_eq!(state.selected, 0);
    state.select(4);
    assert_eq!(state.selected, 4);
    state.select(99);
    assert_eq!(state.selected, 4);
    assert_eq!(NotifySettingsState::open(99).selected, 0);
}

#[test]
fn key_handler_maps_navigation_activation_test_and_close() {
    let mut common = CommonKeymap::from_preset(KeymapPreset::Vim);
    let mut state = NotifySettingsState::open(1);
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Down)),
        NotifySettingsOutcome::Move
    );
    assert_eq!(state.selected, 2);
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Char('k'))),
        NotifySettingsOutcome::Move
    );
    assert_eq!(state.selected, 1);
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Char(' '))),
        NotifySettingsOutcome::Activate(1)
    );
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Enter)),
        NotifySettingsOutcome::Activate(1)
    );
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Char('t'))),
        NotifySettingsOutcome::Test
    );
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Escape)),
        NotifySettingsOutcome::Close
    );
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Char('q'))),
        NotifySettingsOutcome::Close
    );
    assert_eq!(
        handle_notify_settings_key(&mut common, &mut state, key(KeyCode::Char('x'))),
        NotifySettingsOutcome::Ignored
    );
}

#[test]
fn aborted_vim_g_chord_does_not_leak_to_test_or_toggle() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    let mut state = NotifySettingsState::open(1);

    // `g` starts pending chord; trailing `t` aborts without triggering TestNotification.
    assert_eq!(
        handle_notify_settings_key(&mut vim, &mut state, key(KeyCode::Char('g'))),
        NotifySettingsOutcome::Ignored
    );
    assert!(vim.chord.is_pending());
    assert_eq!(
        handle_notify_settings_key(&mut vim, &mut state, key(KeyCode::Char('t'))),
        NotifySettingsOutcome::Ignored
    );
    assert!(!vim.chord.is_pending());

    // `g` then `Space` aborts without triggering Toggle.
    assert_eq!(
        handle_notify_settings_key(&mut vim, &mut state, key(KeyCode::Char('g'))),
        NotifySettingsOutcome::Ignored
    );
    assert!(vim.chord.is_pending());
    assert_eq!(
        handle_notify_settings_key(&mut vim, &mut state, key(KeyCode::Char(' '))),
        NotifySettingsOutcome::Ignored
    );
    assert!(!vim.chord.is_pending());
}

#[test]
fn row_hit_testing_maps_radios_and_checkboxes_and_skips_headings_and_divider() {
    assert_eq!(notify_item_at_row(0), None);
    assert_eq!(notify_item_at_row(1), Some(0));
    assert_eq!(notify_item_at_row(2), Some(1));
    assert_eq!(notify_item_at_row(3), Some(2));
    assert_eq!(notify_item_at_row(4), None);
    assert_eq!(notify_item_at_row(5), None);
    assert_eq!(notify_item_at_row(6), Some(3));
    assert_eq!(notify_item_at_row(7), Some(4));
    assert_eq!(notify_item_at_row(8), Some(5));
    assert_eq!(notify_item_at_row(9), Some(6));
    assert_eq!(notify_item_at_row(10), None);
}

#[test]
fn formats_backend_labels_for_osc_native_ssh_and_tmux() {
    let ghostty_tmux = NotifyCapabilities::detect_from_env(|k| match k {
        "TERM_PROGRAM" => Some("ghostty".to_owned()),
        "TMUX" => Some("/tmp/tmux".to_owned()),
        _ => None,
    });
    assert_eq!(
        format_notify_backend(ghostty_tmux, "Native OS", "SSH"),
        "OSC 777 (Ghostty) (tmux)"
    );

    let ssh = NotifyCapabilities::detect_from_env(|k| match k {
        "SSH_TTY" => Some("/dev/pts/1".to_owned()),
        _ => None,
    });
    assert_eq!(
        format_notify_backend(ssh, "Native OS", "SSH"),
        "OSC 9 (SSH)"
    );

    let native = NotifyCapabilities::detect_from_env(|_| None);
    assert_eq!(
        format_notify_backend(native, "Native OS", "SSH"),
        "Native OS"
    );
}

fn render_modal_to_string(
    size: (u16, u16),
    view: (NotifySettingsState, NotifySettingsValues),
    labels: &NotifySettingsLabels<'_>,
    ctx: (&Theme, &CommonKeymap),
) -> (String, super::NotifySettingsLayout) {
    let (w, h) = size;
    let mut terminal = Terminal::new(TestBackend::new(w, h))
        .unwrap_or_else(|err| unreachable!("test terminal: {err}"));
    let mut layout = None;
    terminal
        .draw(|frame| {
            layout = Some(render_notify_settings_modal(
                frame,
                frame.area(),
                view,
                labels,
                ctx,
            ));
        })
        .unwrap_or_else(|err| unreachable!("draw frame: {err}"));
    let buf = terminal.backend().buffer();
    let mut rendered = String::new();
    for y in 0..h {
        for x in 0..w {
            rendered.push_str(buf[(x, y)].symbol());
        }
        rendered.push('\n');
    }
    let Some(layout) = layout else {
        unreachable!("layout must be recorded");
    };
    (rendered, layout)
}

fn sample_labels() -> NotifySettingsLabels<'static> {
    NotifySettingsLabels {
        title: "Notifications",
        section_mode: "MODE",
        modes: ["Off", "Room chat", "All events"],
        section_options: "OPTIONS",
        options: [
            "Desktop / terminal alert",
            "Terminal bell",
            "Tab title badge",
            "Show message preview",
        ],
        backend_line: "Backend: OSC 777 (Ghostty) (tmux)",
        hint_toggle: "Toggle",
        hint_test: "Test",
        hint_close: "Close",
    }
}

#[test]
fn renders_cleanly_at_80x24_and_120x36() {
    let theme = Theme::resolve(ThemePreset::Kerm, false);
    let common = CommonKeymap::from_preset(KeymapPreset::Default);
    let view = (
        NotifySettingsState::open(1),
        NotifySettingsValues {
            selected_mode: 1,
            options: [true, true, true, false],
        },
    );
    let labels = sample_labels();

    for (w, h) in [(80, 24), (120, 36)] {
        let (rendered, layout) = render_modal_to_string((w, h), view, &labels, (&theme, &common));
        for needle in [
            "Notifications",
            "MODE",
            "OPTIONS",
            "(●) Room chat",
            "[✓] Terminal bell",
            "[ ] Show message preview",
            "Backend: OSC 777 (Ghostty) (tmux)",
        ] {
            assert!(rendered.contains(needle), "missing {needle:?} at {w}x{h}");
        }
        assert_eq!(layout.list.height, 10);
        assert!(layout.modal.width > 0 && layout.footer.width > 0 && layout.cancel_btn.is_some());
    }
}

#[test]
fn notify_settings_footer_reflects_custom_keymap_and_unbinding()
-> Result<(), std::convert::Infallible> {
    let theme = Theme::resolve(ThemePreset::Kerm, false);
    let view = (
        NotifySettingsState::open(1),
        NotifySettingsValues {
            selected_mode: 1,
            options: [true, true, true, false],
        },
    );
    let labels = sample_labels();
    let render = |common: &CommonKeymap| {
        crate::components::modal::tests::render_modal_test(|frame, area| {
            let layout = render_notify_settings_modal(frame, area, view, &labels, (&theme, common));
            (layout, layout.cancel_btn)
        })
    };

    let custom_file = crate::KeymapFile::parse_toml(
        "[common.global]\ndismiss = \"Ctrl+G\"\n\
         [common.nav]\ncancel = []\n\
         [common.modal]\ntoggle = \"x\"\ntest_notification = \"F9\"\n",
    );
    let custom = CommonKeymap::load(KeymapPreset::Default, &custom_file);
    let (rendered, _, cancel_slice) = render(&custom)?;
    assert!(rendered.contains("x Toggle"));
    assert!(rendered.contains("F9 Test"));
    assert!(rendered.contains("Ctrl+G Close"));
    assert!(!rendered.contains("Space Toggle"));
    assert!(!rendered.contains("Esc Close"));
    assert_eq!(cancel_slice.as_deref(), Some("Ctrl+G Close"));

    let fallback_file = crate::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = \"q\"\n",
    );
    let fallback = CommonKeymap::load(KeymapPreset::Default, &fallback_file);
    let (_, _, fallback_cancel) = render(&fallback)?;
    assert_eq!(fallback_cancel.as_deref(), Some("q Close"));

    let unbound_file = crate::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = []\n\
         [common.modal]\ntoggle = []\ntest_notification = []\n",
    );
    let unbound = CommonKeymap::load(KeymapPreset::Default, &unbound_file);
    let (unbound_rendered, _, unbound_cancel) = render(&unbound)?;
    assert_eq!(unbound_cancel, None);
    assert!(!unbound_rendered.contains("Toggle"));
    assert!(!unbound_rendered.contains("Test"));
    assert!(!unbound_rendered.contains("Close"));
    Ok(())
}
