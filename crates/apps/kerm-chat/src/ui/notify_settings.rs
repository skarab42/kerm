//! Centered `/notify` interactive notification settings modal.

use kerm_tui::{
    NotifyCapabilities, NotifyTerminalHint, NotifyTransport, Theme, render_horizontal_divider,
    render_modal_frame, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    config::NotifyMode,
    state::{AppState, NotifySettingsState},
    ui::render_modal_footer,
};

/// Maps a 0-based vertical row offset inside the modal's body area to its interactive item index.
#[must_use]
pub(crate) const fn notify_item_at_row(rel_row: u16) -> Option<usize> {
    match rel_row {
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        6 => Some(3),
        7 => Some(4),
        8 => Some(5),
        9 => Some(6),
        _ => None,
    }
}

/// Renders the `/notify` settings modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal_state: NotifySettingsState,
) {
    let title = t!("notify.title");
    let modal = render_modal_frame(frame, area, (56, 17), &title, &state.theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(10), // mode section + divider + options section
            Constraint::Length(1),  // breathing space
            Constraint::Length(1),  // backend diagnostic line
            Constraint::Length(1),  // footer hints
        ])
        .split(modal.inner);

    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    regions.overlay_list = chunks[0];
    state.layout.set(regions);

    render_settings_body(frame, chunks[0], state, modal_state.selected);
    render_backend_line(frame, chunks[2], state);
    render_notify_footer(frame, chunks[3], state);
}

fn render_settings_body(frame: &mut Frame<'_>, area: Rect, state: &AppState, selected: usize) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // MODE heading + 3 radios
            Constraint::Length(1), // divider
            Constraint::Length(5), // OPTIONS heading + 4 checkboxes
        ])
        .split(area);

    render_mode_section(frame, rows[0], state, selected);
    render_horizontal_divider(frame, rows[1], &state.theme, false);
    render_options_section(frame, rows[2], state, selected);
}

fn render_mode_section(frame: &mut Frame<'_>, area: Rect, state: &AppState, selected: usize) {
    let mode = state.notifications.mode;
    let lines = vec![
        section_heading(&t!("notify.section_mode"), &state.theme),
        radio_row(
            &t!("notify.mode_off"),
            mode == NotifyMode::Off,
            selected == 0,
            &state.theme,
        ),
        radio_row(
            &t!("notify.mode_mentions"),
            mode == NotifyMode::Mentions,
            selected == 1,
            &state.theme,
        ),
        radio_row(
            &t!("notify.mode_all"),
            mode == NotifyMode::All,
            selected == 2,
            &state.theme,
        ),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_options_section(frame: &mut Frame<'_>, area: Rect, state: &AppState, selected: usize) {
    let cfg = state.notifications;
    let lines = vec![
        section_heading(&t!("notify.section_options"), &state.theme),
        checkbox_row(
            &t!("notify.opt_desktop"),
            cfg.desktop,
            selected == 3,
            &state.theme,
        ),
        checkbox_row(
            &t!("notify.opt_bell"),
            cfg.bell,
            selected == 4,
            &state.theme,
        ),
        checkbox_row(
            &t!("notify.opt_title_badge"),
            cfg.title_badge,
            selected == 5,
            &state.theme,
        ),
        checkbox_row(
            &t!("notify.opt_preview"),
            cfg.preview,
            selected == 6,
            &state.theme,
        ),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn section_heading(label: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        format!("  {label}"),
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::BOLD),
    ))
}

fn radio_row(label: &str, active: bool, selected: bool, theme: &Theme) -> Line<'static> {
    let glyph = if active { "(●)" } else { "( )" };
    toggle_row(glyph, active, label, selected, theme)
}

fn checkbox_row(label: &str, checked: bool, selected: bool, theme: &Theme) -> Line<'static> {
    let glyph = if checked { "[✓]" } else { "[ ]" };
    toggle_row(glyph, checked, label, selected, theme)
}

fn toggle_row(
    glyph: &str,
    enabled: bool,
    label: &str,
    selected: bool,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let glyph_style = if selected {
        text_style
    } else if enabled {
        Style::default().fg(theme.accent)
    } else {
        Style::default().fg(theme.text_muted)
    };
    Line::from(vec![
        Span::styled(marker.to_owned(), text_style),
        Span::styled(format!("{glyph} "), glyph_style),
        Span::styled(label.to_owned(), text_style),
    ])
}

fn render_backend_line(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let backend = format_backend_label(state.notify_caps);
    let line_text = t!("notify.backend", backend = backend.as_str());
    let truncated = truncate_to_width(&line_text, usize::from(area.width).saturating_sub(2));
    let line = Line::from(Span::styled(
        format!("  {truncated}"),
        Style::default().fg(state.theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_notify_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let toggle = t!("notify.action_toggle");
    let test = t!("notify.action_test");
    let close = t!("help_modal.close");
    render_modal_footer(
        frame,
        area,
        &[("Space", &toggle), ("t", &test), ("Esc", &close)],
        state,
    );
}

/// Formats a human-readable diagnostic label for the detected [`NotifyCapabilities`].
#[must_use]
pub(crate) fn format_backend_label(caps: NotifyCapabilities) -> String {
    let base = match caps.transport {
        NotifyTransport::NativeOs => t!("notify.backend_native").into_owned(),
        NotifyTransport::Osc99 => format!("OSC 99 ({})", hint_name(caps.hint)),
        NotifyTransport::Osc777 => format!("OSC 777 ({})", hint_name(caps.hint)),
        NotifyTransport::Osc9 => format!("OSC 9 ({})", hint_name(caps.hint)),
    };
    if caps.in_tmux {
        format!("{base} (tmux)")
    } else {
        base
    }
}

fn hint_name(hint: NotifyTerminalHint) -> String {
    match hint {
        NotifyTerminalHint::Kitty => "Kitty".to_owned(),
        NotifyTerminalHint::Ghostty => "Ghostty".to_owned(),
        NotifyTerminalHint::WezTerm => "WezTerm".to_owned(),
        NotifyTerminalHint::Vte => "VTE".to_owned(),
        NotifyTerminalHint::Foot => "foot".to_owned(),
        NotifyTerminalHint::ITerm2 => "iTerm2".to_owned(),
        NotifyTerminalHint::Warp => "Warp".to_owned(),
        NotifyTerminalHint::Ssh => t!("notify.backend_ssh").into_owned(),
        NotifyTerminalHint::NativeOs => t!("notify.backend_native").into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use kerm_tui::{NotifyCapabilities, ThemePreset};
    use ratatui::{Terminal, backend::TestBackend};

    use crate::{
        config::NotifyMode,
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
            state.notifications.mode,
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
