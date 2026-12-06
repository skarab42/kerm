//! Centered Charm-style onboarding card for API token setup and live verification.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    config::shorten_path_display, format::sanitize_terminal_text, state::OnboardingState,
    theme::Theme, ui::build_help_bar_line,
};

/// Renders the centered Charm onboarding screen into `area`.
pub(crate) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
) {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(14), Constraint::Length(1)])
        .split(area);

    let card_area = centered_rect(vertical[0], 78, 17);
    render_card(frame, card_area, onboarding, theme);

    let connect = t!("onboarding.help_connect");
    let remember = t!("onboarding.help_remember");
    let clear = t!("onboarding.help_clear");
    let quit = t!("onboarding.help_quit");
    let help = build_help_bar_line(
        &[
            ("↵", &connect),
            ("Tab", &remember),
            ("Ctrl+U", &clear),
            ("Ctrl+C", &quit),
        ],
        theme,
    );
    frame.render_widget(Paragraph::new(help), vertical[1]);
}

fn render_card(frame: &mut Frame<'_>, area: Rect, onboarding: &OnboardingState, theme: &Theme) {
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(true))
        .title(Span::styled(
            format!(" {} ", t!("onboarding.title")),
            theme.title_style(true),
        ));

    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .horizontal_margin(2)
        .vertical_margin(1)
        .constraints([
            Constraint::Length(2), // intro + token URL
            Constraint::Length(1), // breathing space
            Constraint::Length(3), // masked token input box
            Constraint::Length(1), // breathing space
            Constraint::Length(2), // save checkbox (wraps cleanly on long Windows paths)
            Constraint::Min(2),    // verifying / error feedback
        ])
        .split(inner);

    render_intro(frame, chunks[0], theme);
    render_token_input(frame, chunks[2], onboarding, theme);
    render_save_toggle(frame, chunks[4], onboarding, theme);
    render_feedback(frame, chunks[5], onboarding, theme);
}

fn render_intro(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let lines = vec![
        Line::from(Span::styled(
            t!("onboarding.intro").into_owned(),
            Style::default().fg(theme.text),
        )),
        Line::from(Span::styled(
            t!("onboarding.token_url").into_owned(),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::UNDERLINED),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn render_token_input(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
) {
    let input_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(!onboarding.verifying))
        .title(Span::styled(
            format!(" {} ", t!("onboarding.input_label")),
            Style::default().fg(theme.text_muted),
        ));

    let line = if onboarding.token_input.is_empty() {
        Line::from(Span::styled(
            format!(" {}", t!("onboarding.input_placeholder")),
            Style::default().fg(theme.text_muted),
        ))
    } else {
        let masked = "•".repeat(onboarding.token_input.chars().count());
        Line::from(vec![
            Span::raw(" "),
            Span::styled(masked, Style::default().fg(theme.accent)),
            Span::styled("▌", Style::default().fg(theme.accent_secondary)),
        ])
    };

    frame.render_widget(Paragraph::new(line).block(input_block), area);
}

fn render_save_toggle(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
) {
    let checkbox = if onboarding.save_token { "[x]" } else { "[ ]" };
    let max_path_chars = usize::from(area.width.saturating_sub(4));
    let short_path = shorten_path_display(&onboarding.env_path_display, max_path_chars);

    let lines = vec![
        Line::from(vec![
            Span::styled(
                format!("{checkbox} "),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                t!("onboarding.save_checkbox").into_owned(),
                Style::default().fg(theme.text),
            ),
            Span::styled("  [Tab]", Style::default().fg(theme.text_muted)),
        ]),
        Line::from(Span::styled(
            format!("    {short_path}"),
            Style::default().fg(theme.text_muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_feedback(frame: &mut Frame<'_>, area: Rect, onboarding: &OnboardingState, theme: &Theme) {
    if onboarding.verifying {
        let line = Line::from(Span::styled(
            t!("onboarding.verifying").into_owned(),
            Style::default().fg(theme.accent_secondary),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }

    if let Some(err) = &onboarding.error {
        let safe = sanitize_terminal_text(err);
        let line = Line::from(Span::styled(
            format!("! {safe}"),
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
    }
}

fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = max_width.min(area.width);
    let height = max_height.min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::render;
    use crate::{
        state::OnboardingState,
        theme::{Theme, ThemePreset},
    };

    struct LocaleGuard(String);

    impl LocaleGuard {
        fn set(locale: &str) -> Self {
            let prev = rust_i18n::locale().to_string();
            rust_i18n::set_locale(locale);
            Self(prev)
        }
    }

    impl Drop for LocaleGuard {
        fn drop(&mut self) {
            rust_i18n::set_locale(&self.0);
        }
    }

    #[test]
    fn renders_onboarding_card_without_clipping_long_paths_or_errors()
    -> Result<(), std::convert::Infallible> {
        let _locale = LocaleGuard::set("fr");
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        let theme = Theme::from_preset(ThemePreset::Charm);
        let state = OnboardingState::new(
            r"C:\Users\skara\AppData\Roaming\kirck\kirck\config\.env".to_owned(),
            Some("Token refusé (HTTP 401) : token invalide ou révoqué.".to_owned()),
        );

        terminal.draw(|frame| render(frame, frame.area(), &state, &theme))?;

        let rendered: String = (0..24)
            .map(|y| {
                (0..80)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(rendered.contains("Bienvenue sur kirck"));
        assert!(rendered.contains("manager.infomaniak.com"));
        assert!(rendered.contains(".env"));
        assert!(rendered.contains("HTTP 401"));
        assert!(rendered.contains("[Ctrl+C] Quitter"));
        Ok(())
    }
}
