//! Centered global workspace Search & Saved (flagged) posts modal (`Ctrl+F`, `/search`, `/saved`).

mod rows;

use kerm_tui::{Theme, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use self::rows::render_post_rows;
use super::{render_modal_footer, spinner_glyph};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, SearchModalState, SearchTab},
};

/// Renders the centered Search & Saved modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    let width = area.width.saturating_sub(4).min(74);
    let height = area.height.saturating_sub(4).min(20);
    let title = t!("search.title");
    let frame_areas = render_modal_frame(frame, area, (width, height), &title, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // tab strip
            Constraint::Length(1), // search/filter input
            Constraint::Length(1), // divider
            Constraint::Min(3),    // results / empty / loading
            Constraint::Length(1), // footer keycaps
        ])
        .split(frame_areas.inner);

    render_tab_strip(frame, chunks[0], state, modal);
    render_input_row(frame, chunks[1], modal, &state.theme);
    kerm_tui::render_horizontal_divider(frame, chunks[2], &state.theme, false);
    render_results_body(frame, chunks[3], state, modal);
    render_footer(frame, chunks[4], state, modal);
}

fn render_input_row(frame: &mut Frame<'_>, area: Rect, modal: &SearchModalState, theme: &Theme) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);
    let prompt = Paragraph::new(Line::from(Span::styled(
        "❯ ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )));
    frame.render_widget(prompt, chunks[0]);
    frame.render_widget(&modal.input, chunks[1]);
}

fn render_tab_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &SearchModalState) {
    let theme = &state.theme;
    let search_label = format!(" {} ", t!("search.tab_search"));
    let saved_label = format!(" {} ", t!("search.tab_saved"));
    let active_style = theme.badge_style(theme.accent);
    let inactive_style = Style::default().fg(theme.text_muted);

    let (search_style, saved_style) = match modal.tab {
        SearchTab::Search => (active_style, inactive_style),
        SearchTab::Saved => (inactive_style, active_style),
    };
    let tabs = Line::from(vec![
        Span::styled(search_label, search_style),
        Span::raw(" "),
        Span::styled(saved_label, saved_style),
    ]);

    if let Some(count) = tab_count_label(state, modal)
        && area.width > u16::try_from(tabs.width() + count.len() + 2).unwrap_or(u16::MAX)
    {
        let count_w = u16::try_from(count.len() + 1).unwrap_or(0);
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(1), Constraint::Length(count_w)])
            .split(area);
        frame.render_widget(Paragraph::new(tabs), chunks[0]);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("{count} "),
                Style::default().fg(theme.text_muted),
            )))
            .alignment(Alignment::Right),
            chunks[1],
        );
        return;
    }

    frame.render_widget(Paragraph::new(tabs), area);
}

fn tab_count_label(state: &AppState, modal: &SearchModalState) -> Option<String> {
    if modal.loading {
        return None;
    }
    match modal.tab {
        SearchTab::Search => {
            let count = modal.results.len();
            if count == 0 {
                None
            } else if modal.pagination.has_more {
                Some(format!("{count}+"))
            } else {
                Some(count.to_string())
            }
        }
        SearchTab::Saved => {
            if !modal.saved_loaded {
                return None;
            }
            let count = state.filtered_saved_posts(modal).len();
            (count > 0).then(|| count.to_string())
        }
    }
}

fn render_results_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    if modal.loading || (modal.tab == SearchTab::Search && modal.debounce_ticks > 0) {
        let spinner = spinner_glyph(state.spinner_frame);
        let msg = Line::from(Span::styled(
            format!("  {spinner} {}", t!("search.loading")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(msg), area);
        return;
    }

    let visible = state.search_modal_visible_posts(modal);
    if visible.is_empty() {
        let empty = empty_state_message(modal);
        let line = Line::from(Span::styled(
            format!("  {empty}"),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }

    let status_footer = if modal.tab == SearchTab::Search && modal.pagination.loading_more {
        let spinner = spinner_glyph(state.spinner_frame);
        Some(format!("  · {spinner} {}", t!("search.loading_more")))
    } else if modal.active_has_limitation() {
        Some(format!("  · {}", t!("messages.plan_limit")))
    } else {
        None
    };

    let (list_area, footer_area) = if status_footer.is_some() && area.height >= 3 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(2), Constraint::Length(1)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };

    render_post_rows(frame, list_area, state, modal, &visible);

    if let (Some(line_area), Some(text)) = (footer_area, status_footer) {
        let status_line = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(status_line), line_area);
    }
}

fn empty_state_message(modal: &SearchModalState) -> String {
    match modal.tab {
        SearchTab::Search if modal.submitted_query.is_empty() => {
            t!("search.prompt_hint").into_owned()
        }
        SearchTab::Search => {
            let query = sanitize_terminal_text(&modal.submitted_query);
            t!("search.no_results", query = query.as_str()).into_owned()
        }
        SearchTab::Saved if modal.saved_posts.is_empty() => t!("search.saved_empty").into_owned(),
        SearchTab::Saved => t!("search.saved_no_match").into_owned(),
    }
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &SearchModalState) {
    let (select, switch, close) = (
        t!("search.action_select"),
        t!("search.action_switch"),
        t!("help_modal.close"),
    );
    match modal.tab {
        SearchTab::Search => {
            let trimmed = modal.query().trim();
            let will_search = modal.results.is_empty()
                || (!trimmed.is_empty() && trimmed != modal.submitted_query);
            let enter = if will_search {
                t!("search.action_search")
            } else {
                t!("search.action_jump")
            };
            render_modal_footer(
                frame,
                area,
                &[
                    ("↵", &enter),
                    ("↑/↓", &select),
                    ("Tab", &switch),
                    ("Esc", &close),
                ],
                state,
            );
        }
        SearchTab::Saved => {
            let (jump, unsave) = (t!("search.action_jump"), t!("search.action_unsave"));
            render_modal_footer(
                frame,
                area,
                &[
                    ("↵", &jump),
                    ("↑/↓", &select),
                    ("Tab", &switch),
                    ("Ctrl+D", &unsave),
                    ("Esc", &close),
                ],
                state,
            );
        }
    }
}
