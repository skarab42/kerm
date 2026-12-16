//! Centered `/notify` interactive notification settings modal backed by `kerm-tui`.

use kerm_tui::{NotifySettingsLabels, NotifySettingsValues, render_notify_settings_modal_with};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, NotifySettingsState};

const CHAT_NOTIFY_KEYS: NotifySettingsLabels<'static> = NotifySettingsLabels {
    title: "notify.title",
    section_mode: "notify.section_mode",
    modes: ["notify.mode_off", "notify.mode_mentions", "notify.mode_all"],
    section_options: "notify.section_options",
    options: [
        "notify.opt_desktop",
        "notify.opt_bell",
        "notify.opt_title_badge",
        "notify.opt_preview",
    ],
    backend_line: "notify.backend",
    hint_toggle: "notify.action_toggle",
    hint_test: "notify.action_test",
    hint_close: "help_modal.close",
};

/// Renders the `/notify` settings modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal_state: NotifySettingsState,
) {
    let cfg = state.notifications;
    let values = NotifySettingsValues {
        selected_mode: cfg.mode.as_index(),
        options: [cfg.desktop, cfg.bell, cfg.title_badge, cfg.preview],
    };
    let layout = render_notify_settings_modal_with(
        frame,
        area,
        (modal_state, values, state.notify_caps),
        (
            &CHAT_NOTIFY_KEYS,
            ("notify.backend_native", "notify.backend_ssh"),
            |k| t!(k).into_owned(),
        ),
        &state.theme,
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_list = layout.list;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

#[cfg(test)]
mod tests {
    use kerm_chat_core::config::NotifyMode;
    use kerm_tui::{NotifyCapabilities, ThemePreset};
    use ratatui::{Terminal, backend::TestBackend};

    use crate::{
        state::{AppState, NotifySettingsState, Overlay},
        ui,
    };

    fn render_notify_modal(width: u16, height: u16, state: &AppState) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal =
            Terminal::new(backend).unwrap_or_else(|err| unreachable!("test terminal: {err}"));
        terminal
            .draw(|frame| ui::draw(frame, state))
            .unwrap_or_else(|err| unreachable!("draw frame: {err}"));
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_notify_settings_modal_cleanly_at_80x24_and_120x36() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Charm);
        state.notifications.mode = NotifyMode::Mentions;
        state.notifications.bell = true;
        state.notify_caps = NotifyCapabilities::detect_from_env(|key| match key {
            "TERM_PROGRAM" => Some("ghostty".to_owned()),
            "TMUX" => Some("/tmp/tmux".to_owned()),
            _ => None,
        });
        state.open_overlay(Overlay::NotifySettings(NotifySettingsState::open(
            state.notifications.mode.as_index(),
        )));

        for (w, h) in [(80, 24), (120, 36)] {
            let rendered = render_notify_modal(w, h, &state);
            assert!(
                rendered.contains("Notifications"),
                "missing title at {w}x{h}"
            );
            assert!(rendered.contains("MODE"), "missing MODE heading at {w}x{h}");
            assert!(
                rendered.contains("OPTIONS"),
                "missing OPTIONS heading at {w}x{h}"
            );
            assert!(
                rendered.contains("(●) Mentions & DMs"),
                "missing active radio at {w}x{h}"
            );
            assert!(
                rendered.contains("[✓] Terminal bell"),
                "missing checked bell checkbox at {w}x{h}"
            );
            assert!(
                rendered.contains("OSC 777 (Ghostty) (tmux)"),
                "missing backend diagnostic at {w}x{h}"
            );
            let regions = state.layout.get();
            assert!(regions.overlay_modal.width > 0);
            assert_eq!(regions.overlay_list.height, 10);
            assert!(regions.modal_cancel_btn.width > 0);
        }
    }
}
