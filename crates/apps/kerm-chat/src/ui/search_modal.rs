//! Centered global workspace Search, Files & Saved (flagged) posts modal (`Ctrl+F`, `/search`, `/saved`).

pub(super) mod chips;
mod footer;
pub(super) mod rows;
#[cfg(test)]
mod tests;

use kerm_tui::{Theme, modal_filterable_confirm_key, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use self::{
    chips::{filter_label, render_file_filter_chips},
    footer::render_footer,
    rows::{render_file_rows, render_post_rows},
};
use super::overlays::render_textarea_input_row;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, SearchModalState, SearchTab},
};

/// Renders the centered Search, Files & Saved modal overlay over `area`.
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

    let completion = state.search_operator_completion(modal);
    let has_completion = completion.is_some();
    let is_files = modal.tab == SearchTab::Files;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(modal_row_constraints(has_completion, is_files))
        .split(frame_areas.inner);

    let mut row = 0;
    render_tab_strip(frame, chunks[row], state, modal);
    row += 2; // 1-row breathing spacer between tabs and search input
    render_textarea_input_row(frame, chunks[row], &modal.input, true, &state.theme);
    row += 1;
    if let Some(ref completed) = completion {
        kerm_tui::render_inline_completion_strip(
            frame,
            chunks[row],
            &modal.input,
            &completed.candidates,
            &state.theme,
        );
        row += 1;
    }
    if is_files {
        row += 1; // 1-row breathing spacer between input and file-type filter chips
        render_file_filter_chips(frame, chunks[row], state, modal.file_search.filter);
        row += 1;
    }
    kerm_tui::render_input_divider(frame, chunks[row], &state.theme);
    row += 1;
    render_results_body(frame, chunks[row], state, modal);
    row += 1;
    render_footer(frame, chunks[row], state, modal, has_completion);
}

fn modal_row_constraints(has_completion: bool, is_files: bool) -> Vec<Constraint> {
    let mut constraints = Vec::with_capacity(9);
    constraints.push(Constraint::Length(1)); // tab strip
    constraints.push(Constraint::Length(1)); // breathing spacer
    constraints.push(Constraint::Length(1)); // search/filter input
    if has_completion {
        constraints.push(Constraint::Length(1)); // operator completion strip
    }
    if is_files {
        constraints.push(Constraint::Length(1)); // breathing spacer below input
        constraints.push(Constraint::Length(1)); // file type filter chips
    }
    constraints.push(Constraint::Length(1)); // divider / spacer
    constraints.push(Constraint::Min(3)); // results / empty / loading
    constraints.push(Constraint::Length(1)); // footer keycaps
    constraints
}

fn render_tab_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &SearchModalState) {
    let (tabs, tab_rects) = build_tab_strip_line(area, modal.tab, &state.theme);
    let mut regions = state.layout.get();
    regions.search_tabs = tab_rects;
    state.layout.set(regions);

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
                Style::default().fg(state.theme.text_muted),
            )))
            .alignment(Alignment::Right),
            chunks[1],
        );
        return;
    }

    frame.render_widget(Paragraph::new(tabs), area);
}

fn build_tab_strip_line(
    area: Rect,
    active_tab: SearchTab,
    theme: &Theme,
) -> (Line<'static>, [Rect; 4]) {
    let active_style = theme.badge_style(theme.accent);
    let inactive_style = Style::default().fg(theme.text_muted);
    let labels = [
        format!(" {} ", t!("search.tab_search")),
        format!(" {} ", t!("search.tab_files")),
        format!(" {} ", t!("search.tab_mentions")),
        format!(" {} ", t!("search.tab_saved")),
    ];
    let mut spans = Vec::with_capacity(7);
    let mut tab_rects = [Rect::default(); 4];
    let mut x = area.x;
    for (tab, label) in SearchTab::ALL.into_iter().zip(labels) {
        let idx = tab.index();
        if idx > 0 {
            spans.push(Span::raw(" "));
            x = x.saturating_add(1);
        }
        let w = u16::try_from(Span::raw(label.as_str()).width()).unwrap_or(u16::MAX);
        let clamped_w = w.min(area.right().saturating_sub(x));
        if clamped_w > 0 {
            tab_rects[idx] = Rect::new(x, area.y, clamped_w, 1);
        }
        let style = if tab == active_tab {
            active_style
        } else {
            inactive_style
        };
        spans.push(Span::styled(label, style));
        x = x.saturating_add(w);
    }
    (Line::from(spans), tab_rects)
}

fn tab_count_label(state: &AppState, modal: &SearchModalState) -> Option<String> {
    if modal.loading {
        return None;
    }
    match modal.tab {
        SearchTab::Search => format_paginated_count(modal.results.len(), modal.pagination.has_more),
        SearchTab::Files => format_paginated_count(
            modal.visible_files().len(),
            modal.file_search.pagination.has_more,
        ),
        SearchTab::Mentions => {
            if !modal.mentions.loaded {
                return None;
            }
            format_paginated_count(
                state.filtered_mentions_posts(modal).len(),
                modal.mentions.pagination.has_more,
            )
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

fn format_paginated_count(count: usize, has_more: bool) -> Option<String> {
    if count == 0 {
        None
    } else if has_more {
        Some(format!("{count}+"))
    } else {
        Some(count.to_string())
    }
}

fn render_results_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    let is_debouncing =
        matches!(modal.tab, SearchTab::Search | SearchTab::Files) && modal.debounce_ticks > 0;
    if modal.loading || is_debouncing {
        let spinner = state.spinner_glyph();
        let msg = Line::from(Span::styled(
            format!("  {spinner} {}", t!("search.loading")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(msg), area);
        return;
    }
    if state.search_modal_visible_len(modal) == 0 {
        let loading_more = (modal.tab == SearchTab::Files
            && modal.file_search.pagination.loading_more)
            || (modal.tab == SearchTab::Mentions && modal.mentions.pagination.loading_more);
        let text = if loading_more {
            let spinner = state.spinner_glyph();
            format!("  {spinner} {}", t!("search.loading_more"))
        } else {
            format!("  {}", empty_state_message(state, modal))
        };
        let line = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }
    render_populated_results(frame, area, state, modal);
}

fn render_populated_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    let status_footer = results_status_footer(state, modal);
    let (list_area, footer_area) = if status_footer.is_some() && area.height >= 3 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(2), Constraint::Length(1)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };
    if modal.tab == SearchTab::Files {
        let visible = modal.visible_files();
        render_file_rows(frame, list_area, state, modal, &visible);
    } else {
        let visible = state.search_modal_visible_posts(modal);
        render_post_rows(frame, list_area, state, modal, &visible);
    }
    if let (Some(line_area), Some(text)) = (footer_area, status_footer) {
        let status_line = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(status_line), line_area);
    }
}

fn results_status_footer(state: &AppState, modal: &SearchModalState) -> Option<String> {
    let loading_more = match modal.tab {
        SearchTab::Search => modal.pagination.loading_more,
        SearchTab::Files => modal.file_search.pagination.loading_more,
        SearchTab::Mentions => modal.mentions.pagination.loading_more,
        SearchTab::Saved => false,
    };
    if loading_more {
        let spinner = state.spinner_glyph();
        Some(format!("  · {spinner} {}", t!("search.loading_more")))
    } else if modal.active_has_limitation() {
        Some(format!("  · {}", t!("messages.plan_limit")))
    } else {
        None
    }
}

fn empty_state_message(state: &AppState, modal: &SearchModalState) -> String {
    match modal.tab {
        SearchTab::Search => empty_search_message(state, &modal.submitted_query),
        SearchTab::Files => empty_files_message(modal),
        SearchTab::Mentions if modal.mentions.posts.is_empty() => {
            t!("search.mentions_empty").into_owned()
        }
        SearchTab::Mentions => t!("search.mentions_no_match").into_owned(),
        SearchTab::Saved if modal.saved_posts.is_empty() => state
            .keymap
            .messages
            .primary_key(crate::keymap::ChatMessagesAction::Bookmark)
            .map_or_else(
                || t!("search.saved_empty_no_key").into_owned(),
                |key| t!("search.saved_empty", key = key.as_str()).into_owned(),
            ),
        SearchTab::Saved => t!("search.saved_no_match").into_owned(),
    }
}

fn empty_search_message(state: &AppState, submitted: &str) -> String {
    if submitted.is_empty() {
        modal_filterable_confirm_key(&state.keymap.common).map_or_else(
            || t!("search.prompt_hint_no_key").into_owned(),
            |key| t!("search.prompt_hint", key = key.as_str()).into_owned(),
        )
    } else {
        let query = sanitize_terminal_text(submitted);
        t!("search.no_results", query = query.as_str()).into_owned()
    }
}

fn empty_files_message(modal: &SearchModalState) -> String {
    if modal.file_search.submitted_query.is_empty() {
        t!("search.files_prompt_hint").into_owned()
    } else if modal.file_search.files.is_empty() {
        let query = sanitize_terminal_text(&modal.file_search.submitted_query);
        t!("search.files_no_results", query = query.as_str()).into_owned()
    } else {
        let label = filter_label(modal.file_search.filter);
        t!("search.files_filter_no_match", filter = label.as_str()).into_owned()
    }
}
