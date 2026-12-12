//! Centered global workspace Search & Saved (flagged) posts modal (`Ctrl+F`, `/search`, `/saved`).

use kerm_chat_api::models::post::Post;
use kerm_tui::{
    Theme, format_date, format_inline_text, list_window, render_modal_frame, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::{message_item::resolve_author, render_modal_footer, spinner_glyph};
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

    render_tab_strip(frame, chunks[0], modal, &state.theme);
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

fn render_tab_strip(frame: &mut Frame<'_>, area: Rect, modal: &SearchModalState, theme: &Theme) {
    let search_label = format!(" {} ", t!("search.tab_search"));
    let saved_label = format!(" {} ", t!("search.tab_saved"));
    let active_style = theme.badge_style(theme.accent);
    let inactive_style = Style::default().fg(theme.text_muted);

    let (search_style, saved_style) = match modal.tab {
        SearchTab::Search => (active_style, inactive_style),
        SearchTab::Saved => (inactive_style, active_style),
    };
    let line = Line::from(vec![
        Span::styled(search_label, search_style),
        Span::raw(" "),
        Span::styled(saved_label, saved_style),
    ]);
    frame.render_widget(Paragraph::new(line), area);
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

    let (list_area, limit_area) = if modal.active_has_limitation() && area.height >= 3 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(2), Constraint::Length(1)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };

    render_post_rows(frame, list_area, state, modal, &visible);

    if let Some(lim_area) = limit_area {
        let limit_line = Line::from(Span::styled(
            format!("  · {}", t!("messages.plan_limit")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(limit_line), lim_area);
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

fn render_post_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
    visible: &[&Post],
) {
    let visible_slots = (usize::from(area.height) / 2).max(1);
    let selected = modal.selected.min(visible.len().saturating_sub(1));
    let (start, end) = list_window(selected, visible.len(), visible_slots);

    let rendered_height = u16::try_from((end - start).saturating_mul(2))
        .unwrap_or(area.height)
        .min(area.height);
    let mut regions = state.layout.get();
    regions.overlay_list = Rect {
        height: rendered_height,
        ..area
    };
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let width = usize::from(area.width);
    let mut lines = Vec::with_capacity((end - start) * 2);
    for (offset, post) in visible[start..end].iter().enumerate() {
        let is_selected = start + offset == selected;
        append_result_item(&mut lines, post, is_selected, width, state);
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn append_result_item(
    out: &mut Vec<Line<'static>>,
    post: &Post,
    selected: bool,
    width: usize,
    state: &AppState,
) {
    let theme = &state.theme;
    let channel = sanitize_terminal_text(&state.channel_display_target(post.channel_id));
    let author = resolve_author(post, state).name;
    let date = format_date(i64::try_from(post.create_at).unwrap_or(i64::MAX));
    let thread_cue = if post.root_id.is_some() { " ↳" } else { "" };

    let header_raw = if channel.is_empty() {
        format!("{author} · {date}{thread_cue}")
    } else {
        format!("{channel} · {author} · {date}{thread_cue}")
    };
    let header_text = truncate_to_width(&header_raw, width.saturating_sub(2));

    let raw_body = if post.message.trim().is_empty() {
        post.attachment_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    let single_line = raw_body.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview_text =
        truncate_to_width(&format_inline_text(&single_line), width.saturating_sub(4));

    if selected {
        let sel = theme.selection_style();
        out.push(Line::from(vec![
            Span::styled("▎ ", sel.add_modifier(Modifier::BOLD)),
            Span::styled(header_text, sel.add_modifier(Modifier::BOLD)),
        ]));
        out.push(Line::from(vec![
            Span::styled("▎   ", sel),
            Span::styled(preview_text, sel),
        ]));
    } else {
        out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(header_text, Style::default().fg(theme.text_muted)),
        ]));
        out.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(preview_text, Style::default().fg(theme.text)),
        ]));
    }
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &SearchModalState) {
    let select = t!("search.action_select");
    let switch = t!("search.action_switch");
    let close = t!("help_modal.close");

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
            let jump = t!("search.action_jump");
            let unsave = t!("search.action_unsave");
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
