//! Centered onboarding screen for API token setup and live verification.

use kerm_tui::{
    BrandIcon, CommonComposerAction, CommonGlobalAction, CommonNavAction, Theme,
    render_brand_card_header, shorten_path_display, split_brand_card,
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
    keymap::ChatKeymap,
    state::{OnboardingFeedback, OnboardingFocus, OnboardingSaveMode, OnboardingState},
    ui::build_help_bar_line,
};

/// Renders the centered onboarding screen into `area`.
pub(crate) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
    keymap: &ChatKeymap,
) {
    kerm_tui::fill_surface(frame, area, theme.surface_base);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(14), Constraint::Length(1)])
        .split(area);

    let has_feedback = onboarding.feedback.is_some();
    let stage_height = if has_feedback { 17 } else { 14 };
    let stage_area = kerm_tui::centered_rect(vertical[0], 82, stage_height);
    render_card(frame, stage_area, onboarding, theme, keymap);

    let connect = t!("onboarding.help_connect");
    let focus = t!("onboarding.help_focus");
    let clear = t!("onboarding.help_clear");
    let quit = t!("onboarding.help_quit");
    let mut items: Vec<(String, &str)> = Vec::new();
    if let Some(k) = keymap.common.nav.primary_key(CommonNavAction::Confirm) {
        items.push((k, connect.as_ref()));
    }
    if let Some(k) = keymap
        .common
        .global
        .primary_key(CommonGlobalAction::FocusNext)
    {
        items.push((k, focus.as_ref()));
    }
    if let Some(k) = keymap
        .common
        .composer
        .primary_key(CommonComposerAction::ClearInput)
    {
        items.push((k, clear.as_ref()));
    }
    if let Some(k) = keymap.common.global.primary_key(CommonGlobalAction::Quit) {
        items.push((k, quit.as_ref()));
    }
    let refs: Vec<(&str, &str)> = items.iter().map(|(k, l)| (k.as_str(), *l)).collect();
    let help = build_help_bar_line(&refs, theme);
    frame.render_widget(Paragraph::new(help), vertical[1]);
}

fn render_card(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
    keymap: &ChatKeymap,
) {
    let form_area = split_brand_card(frame, area, BrandIcon::Chat, theme);
    let has_feedback = onboarding.feedback.is_some();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                       // brand pill + title + subtle rule
            Constraint::Length(1),                       // breathing space
            Constraint::Length(2),                       // intro + full token URL
            Constraint::Length(1),                       // breathing space
            Constraint::Length(3),                       // masked token input box
            Constraint::Length(1),                       // breathing space
            Constraint::Length(4),                       // storage radio group (header + 3 modes)
            Constraint::Length(u16::from(has_feedback)), // breathing space before feedback
            Constraint::Min(if has_feedback { 2 } else { 0 }), // verifying / error feedback
        ])
        .split(form_area);

    let brand = t!("app.name");
    let title = t!("onboarding.title");
    render_brand_card_header(frame, chunks[0], &brand, &title, theme);
    render_intro(frame, chunks[2], theme);
    render_token_input(frame, chunks[4], onboarding, theme);
    render_storage_radio_group(frame, chunks[6], onboarding, theme, keymap);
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
        focused: !onboarding.is_verifying() && onboarding.focus == OnboardingFocus::TokenInput,
        masked: true,
    };
    kerm_tui::render_input_box(frame, area, &props, theme);
}

fn radio_option_line(
    selected: bool,
    focused: bool,
    label: &str,
    hint: &str,
    theme: &Theme,
) -> Line<'static> {
    let (bullet, bullet_style, label_style) = if selected && focused {
        (
            "  (•) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )
    } else if selected {
        (
            "  (•) ",
            Style::default().fg(theme.accent),
            Style::default().fg(theme.text),
        )
    } else {
        (
            "  ( ) ",
            Style::default().fg(theme.text_muted),
            Style::default().fg(theme.text_muted),
        )
    };
    let mut spans = vec![
        Span::styled(bullet, bullet_style),
        Span::styled(label.to_owned(), label_style),
    ];
    if !hint.is_empty() {
        spans.push(Span::styled(
            format!(" {hint}"),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

fn keyring_option_line(
    onboarding: &OnboardingState,
    focused: bool,
    theme: &Theme,
) -> Line<'static> {
    let is_keyring = onboarding.storage.mode == OnboardingSaveMode::Keyring;
    let (label, hint) = if onboarding.storage.strict_keyring {
        (
            t!("onboarding.save_mode_keyring_strict"),
            t!("onboarding.save_mode_keyring_strict_hint"),
        )
    } else {
        (
            t!("onboarding.save_mode_keyring_auto"),
            t!("onboarding.save_mode_keyring_auto_hint"),
        )
    };
    radio_option_line(is_keyring, focused, label.as_ref(), hint.as_ref(), theme)
}

fn storage_focus_hint(focused: bool, keymap: &ChatKeymap) -> String {
    if !focused {
        return keymap
            .common
            .global
            .primary_key(CommonGlobalAction::FocusNext)
            .map_or_else(String::new, |k| format!("  {k}"));
    }
    match (
        keymap.common.nav.primary_key(CommonNavAction::MoveUp),
        keymap.common.nav.primary_key(CommonNavAction::MoveDown),
    ) {
        (Some(u), Some(d)) => format!("  {u}/{d}"),
        (Some(u), None) => format!("  {u}"),
        (None, Some(d)) => format!("  {d}"),
        (None, None) => String::new(),
    }
}

fn render_storage_radio_group(
    frame: &mut Frame<'_>,
    area: Rect,
    onboarding: &OnboardingState,
    theme: &Theme,
    keymap: &ChatKeymap,
) {
    let focused = !onboarding.is_verifying() && onboarding.focus == OnboardingFocus::StorageMode;
    let mode = onboarding.storage.mode;
    let env_label = t!("onboarding.save_mode_env");
    let env_prefix_width = Span::raw(format!("  ( ) {env_label} ()")).width();
    let short_env = shorten_path_display(
        &onboarding.env_path_display,
        usize::from(area.width).saturating_sub(env_prefix_width),
    );
    let env_hint = format!("({short_env})");
    let header_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let hint_key = storage_focus_hint(focused, keymap);

    let lines = vec![
        Line::from(vec![
            Span::styled(t!("onboarding.storage_heading").into_owned(), header_style),
            Span::styled(hint_key, Style::default().fg(theme.text_muted)),
        ]),
        keyring_option_line(onboarding, focused, theme),
        radio_option_line(
            mode == OnboardingSaveMode::EnvFile,
            focused,
            env_label.as_ref(),
            &env_hint,
            theme,
        ),
        radio_option_line(
            mode == OnboardingSaveMode::SessionOnly,
            focused,
            t!("onboarding.save_mode_session").as_ref(),
            t!("onboarding.save_mode_session_hint").as_ref(),
            theme,
        ),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_feedback(frame: &mut Frame<'_>, area: Rect, onboarding: &OnboardingState, theme: &Theme) {
    match &onboarding.feedback {
        Some(OnboardingFeedback::Verifying) => {
            let line = Line::from(Span::styled(
                t!("onboarding.verifying").into_owned(),
                Style::default().fg(theme.accent_secondary),
            ));
            frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        }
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
    use crate::{i18n::TestLocaleGuard, keymap::ChatKeymap, state::OnboardingState};

    fn render_onboarding_text(
        state: &OnboardingState,
        theme: &Theme,
    ) -> Result<String, std::convert::Infallible> {
        let km = ChatKeymap::default();
        render_onboarding_text_with_keymap(state, theme, &km)
    }

    fn render_onboarding_text_with_keymap(
        state: &OnboardingState,
        theme: &Theme,
        km: &ChatKeymap,
    ) -> Result<String, std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        terminal.draw(|frame| render(frame, frame.area(), state, theme, km))?;
        Ok((0..24)
            .map(|y| {
                (0..80)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    #[test]
    fn renders_onboarding_card_without_clipping_long_paths_or_errors()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("fr");
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let state = OnboardingState::new(
            r"C:\Users\skara\AppData\Roaming\kerm\config\.env".to_owned(),
            Some("Token refusé (HTTP 401) : token invalide ou révoqué.".to_owned()),
        );
        let rendered = render_onboarding_text(&state, &theme)?;

        assert!(rendered.contains("Connexion à ton espace kChat"));
        assert!(rendered.contains("KRM-01"));
        assert!(rendered.contains('●'));
        assert!(rendered.contains("manager.infomaniak.com"));
        assert!(rendered.contains("token/list"));
        assert!(rendered.contains(".env"));
        assert!(rendered.contains("HTTP 401"));
        assert!(rendered.contains("Ctrl+C Quitter"));
        Ok(())
    }

    #[test]
    fn renders_post_logout_notice_without_error_styling() -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let state = OnboardingState::with_notice(
            r"C:\Users\skara\AppData\Roaming\kerm\config\.env".to_owned(),
            kerm_core::AuthBackend::Keyring,
            "Signed out — stored token removed.".to_owned(),
        );

        let km = ChatKeymap::default();
        terminal.draw(|frame| render(frame, frame.area(), &state, &theme, &km))?;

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

    #[test]
    fn renders_all_onboarding_storage_modes_clearly_at_80x24()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let env_path = "/home/alice/.config/kerm/.env";

        let cases = [
            (
                super::OnboardingSaveMode::Keyring,
                false,
                "(•) OS keyring (recommended)",
            ),
            (
                super::OnboardingSaveMode::Keyring,
                true,
                "(•) OS keyring (strict)",
            ),
            (super::OnboardingSaveMode::EnvFile, false, "(•) .env file ("),
            (
                super::OnboardingSaveMode::EnvFile,
                true,
                "( ) OS keyring (strict)",
            ),
            (
                super::OnboardingSaveMode::SessionOnly,
                false,
                "(•) Do not save (this session only)",
            ),
        ];

        for (mode, strict, expected) in cases {
            let mut state = OnboardingState::new(env_path.to_owned(), None);
            state.storage.mode = mode;
            state.storage.strict_keyring = strict;
            let rendered = render_onboarding_text(&state, &theme)?;
            assert!(rendered.contains("Token storage"));
            assert!(rendered.contains("OS keyring"));
            assert!(rendered.contains(".env file ("));
            assert!(!rendered.contains(".env file  ("));
            assert!(rendered.contains("Do not save"));
            assert!(!rendered.contains("Fallback:"));
            assert!(
                rendered.contains(expected),
                "mode {mode:?} (strict={strict}) missing {expected}"
            );
        }
        Ok(())
    }

    #[test]
    fn renders_long_env_path_in_radio_group_with_single_ellipsis_at_80x24()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let long_path = "/Users/example-developer/Library/Application Support/very/deep/nested/kerm/config/.env";
        let state = OnboardingState::new(long_path.to_owned(), None);
        let rendered = render_onboarding_text(&state, &theme)?;
        let env_row = rendered.lines().find(|line| line.contains(".env file"));
        assert!(env_row.is_some(), "expected .env file row");
        if let Some(row) = env_row {
            assert!(row.contains(".env)"), "expected .env) suffix in {row:?}");
            assert!(
                row.matches('…').count() <= 1,
                "expected at most one ellipsis in {row:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn renders_distinct_focus_between_token_input_and_storage_radio_group()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let mut state = OnboardingState::new("/home/alice/.config/kerm/.env".to_owned(), None);

        // TokenInput focused: header shows Tab in muted style.
        let unfocused_text = render_onboarding_text(&state, &theme)?;
        assert!(unfocused_text.contains("Token storage  Tab"));

        // StorageMode focused: header shows ↑/↓ in bold accent (without redundant · Tab).
        state.focus = super::OnboardingFocus::StorageMode;
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let km = ChatKeymap::default();
        terminal.draw(|frame| render(frame, frame.area(), &state, &theme, &km))?;
        let buffer = terminal.backend().buffer();
        let mut header_pos = None;
        for y in 0..24 {
            let row: String = (0..80).map(|x| buffer[(x, y)].symbol()).collect();
            assert!(!row.contains("↑/↓ · Tab"));
            if let Some(idx) = row.find("Token storage  ↑/↓") {
                header_pos = Some((u16::try_from(idx).unwrap_or(0), y));
                break;
            }
        }
        assert!(header_pos.is_some(), "expected focused storage header");
        if let Some((x, y)) = header_pos {
            let cell = &buffer[(x, y)];
            assert_eq!(cell.fg, theme.accent);
            assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
        }
        Ok(())
    }

    #[test]
    fn renders_custom_common_keymap_hints_in_onboarding_help_bar()
    -> Result<(), std::convert::Infallible> {
        let _locale = TestLocaleGuard::set("en");
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let state = OnboardingState::new("/home/alice/.config/kerm/.env".to_owned(), None);
        let file = kerm_tui::KeymapFile::parse_toml(
            "[common.global]\nfocus_next = [\"F6\"]\nquit = [\"Ctrl+Q\"]\n\
             [common.composer]\nclear_input = [\"Ctrl+K\"]\n",
        );
        let km = ChatKeymap::load(kerm_tui::KeymapPreset::Default, &file);
        let rendered = render_onboarding_text_with_keymap(&state, &theme, &km)?;
        assert!(rendered.contains("F6 Focus"));
        assert!(rendered.contains("Ctrl+K Clear"));
        assert!(rendered.contains("Ctrl+Q Quit"));
        assert!(rendered.contains("Token storage  F6"));
        Ok(())
    }
}
