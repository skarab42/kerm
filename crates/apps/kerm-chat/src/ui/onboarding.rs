//! Centered onboarding screen for API token setup and live verification.

use kerm_tui::{
    BrandIcon, Theme, render_brand_card_header, shorten_path_display, split_brand_card,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{OnboardingFeedback, OnboardingState},
    ui::build_help_bar_line,
};

/// Renders the centered onboarding screen into `area`.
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

    let has_feedback = onboarding.verifying || onboarding.feedback.is_some();
    let stage_height = if has_feedback { 15 } else { 12 };
    let stage_area = kerm_tui::centered_rect(vertical[0], 82, stage_height);
    render_card(frame, stage_area, onboarding, theme);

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
    let form_area = split_brand_card(frame, area, BrandIcon::Chat, theme);
    let has_feedback = onboarding.verifying || onboarding.feedback.is_some();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                       // brand pill + title + subtle rule
            Constraint::Length(1),                       // breathing space
            Constraint::Length(2),                       // intro + full token URL
            Constraint::Length(1),                       // breathing space
            Constraint::Length(3),                       // masked token input box
            Constraint::Length(1),                       // breathing space
            Constraint::Length(2),                       // save checkbox + path
            Constraint::Length(u16::from(has_feedback)), // breathing space before feedback
            Constraint::Min(if has_feedback { 2 } else { 0 }), // verifying / error feedback
        ])
        .split(form_area);

    let brand = t!("app.name");
    let title = t!("onboarding.title");
    render_brand_card_header(frame, chunks[0], &brand, &title, theme);
    render_intro(frame, chunks[2], theme);
    render_token_input(frame, chunks[4], onboarding, theme);
    render_save_toggle(frame, chunks[6], onboarding, theme);
    if has_feedback {
        render_feedback(frame, chunks[8], onboarding, theme);
    }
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
    let label = t!("onboarding.input_label");
    let placeholder = t!("onboarding.input_placeholder");
    let props = kerm_tui::InputBoxProps {
        label: &label,
        value: &onboarding.token_input,
        placeholder: &placeholder,
        focused: !onboarding.verifying,
        masked: true,
    };
    kerm_tui::render_input_box(frame, area, &props, theme);
}

fn render_save_toggle(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
) {
    let checkbox = if onboarding.save_token { "[x]" } else { "[ ]" };
    let max_path_width = usize::from(area.width.saturating_sub(4));
    let short_path = shorten_path_display(&onboarding.env_path_display, max_path_width);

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

    match &onboarding.feedback {
        Some(OnboardingFeedback::Error(err)) => {
            let safe = sanitize_terminal_text(err);
            let line = Line::from(Span::styled(
                format!("! {safe}"),
                Style::default()
                    .fg(theme.error)
                    .add_modifier(Modifier::BOLD),
            ));
            frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        }
        Some(OnboardingFeedback::Info(notice)) => {
            let safe = sanitize_terminal_text(notice);
            let line = Line::from(Span::styled(
                safe,
                Style::default().fg(theme.accent_secondary),
            ));
            frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use kerm_tui::{Theme, ThemePreset};
    use ratatui::{Terminal, backend::TestBackend};

    use super::render;
    use crate::{i18n::TestLocaleGuard, state::OnboardingState};

    #[test]
    fn renders_onboarding_card_without_clipping_long_paths_or_errors()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("fr");
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        let theme = Theme::from_preset(ThemePreset::Charm);
        let state = OnboardingState::new(
            r"C:\Users\skara\AppData\Roaming\kerm\config\.env".to_owned(),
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

        assert!(rendered.contains("Connexion à ton espace kChat"));
        assert!(rendered.contains("KRM-01"));
        assert!(rendered.contains('●'));
        assert!(rendered.contains("manager.infomaniak.com"));
        assert!(rendered.contains("token/list"));
        assert!(rendered.contains(".env"));
        assert!(rendered.contains("HTTP 401"));
        assert!(rendered.contains("[Ctrl+C] Quitter"));
        Ok(())
    }

    #[test]
    fn renders_post_logout_notice_without_error_styling() -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        let theme = Theme::from_preset(ThemePreset::Charm);
        let state = OnboardingState::with_notice(
            "OS keyring".to_owned(),
            "Signed out — stored token removed.".to_owned(),
        );

        terminal.draw(|frame| render(frame, frame.area(), &state, &theme))?;

        let buffer = terminal.backend().buffer();
        let mut found_row = None;
        for y in 0..24 {
            let row: String = (0..80).map(|x| buffer[(x, y)].symbol()).collect();
            if row.contains("Signed out") {
                assert!(!row.contains("! Signed out"));
                found_row = Some((y, row));
                break;
            }
        }
        let Some((y, row)) = found_row else {
            assert!(found_row.is_some(), "expected logout notice row");
            return Ok(());
        };
        let x = u16::try_from(row.find("Signed out").unwrap_or(0)).unwrap_or(0);
        let cell = &buffer[(x, y)];
        assert_eq!(cell.fg, theme.accent_secondary);
        assert_ne!(cell.fg, theme.error);
        assert!(!cell.modifier.contains(ratatui::style::Modifier::BOLD));
        Ok(())
    }
}
