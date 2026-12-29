//! Dedicated Threads view (`All` / `Unread`) list pane and empty detail placeholder.

mod rows;

use kerm_tui::{pair_key, prepare_pane_header};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use rust_i18n::t;

use self::rows::build_thread_row;
use super::composer::render_banner_if_present;
use crate::{
    keymap::ChatThreadsAction,
    state::{AppState, FocusPane, Overlay, ThreadsFilter},
};

/// Renders a full-height tabbed workspace view shell (header, optional focus rule, body, and toast).
pub(super) fn render_tabbed_view_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    focused: bool,
    render_parts: (
        impl FnOnce(&mut Frame<'_>, Rect, &AppState, bool),
        impl FnOnce(&mut Frame<'_>, Rect, &AppState, bool),
    ),
) {
    let (draw_header, draw_body) = render_parts;
    let header_h = kerm_tui::header_height(frame.area().height, &state.theme);
    let top_gap = u16::from(header_h >= 3);
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),
            Constraint::Length(top_gap),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(area);
    let text_row = prepare_pane_header(
        frame,
        sections[0],
        state.theme.surface_input,
        focused,
        &state.theme,
    );
    draw_header(frame, text_row, state, focused);
    draw_body(frame, sections[2], state, focused);
    render_banner_if_present(frame, sections[2], sections[3], sections[3].y, state);
}

/// Renders the dedicated Threads list column (header with `All` / `Unread` tabs + 2-line thread rows).
pub(crate) fn render_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::ThreadsList && state.overlay == Overlay::None;
    render_tabbed_view_shell(frame, area, state, focused, (render_header, render_body));
}

/// Renders the quiet placeholder shown in the right split pane when no thread is open yet.
pub(crate) fn render_empty_detail(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let mid_y = area.y + area.height / 2;
    let prompt_area = Rect {
        x: area.x,
        y: mid_y,
        width: area.width,
        height: 1,
    };
    let line = Line::from(Span::styled(
        t!("threads.select_prompt").into_owned(),
        Style::default()
            .fg(state.theme.text_muted)
            .add_modifier(Modifier::DIM),
    ));
    frame.render_widget(
        Paragraph::new(line).alignment(Alignment::Center),
        prompt_area,
    );
}

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState, focused: bool) {
    let theme = &state.theme;
    let title = format!(" ↳ {}  ", t!("threads.title"));
    let all_label = t!("threads.tab_all").into_owned();
    let inbox = &state.threads_view.inbox;
    let unread_label = if inbox.unread_threads_count > 0 {
        t!(
            "threads.tab_unread_count",
            count = inbox.unread_threads_count
        )
        .into_owned()
    } else {
        t!("threads.tab_unread").into_owned()
    };

    let all_style = tab_style(inbox.filter == ThreadsFilter::All, theme);
    let unread_style = tab_style(inbox.filter == ThreadsFilter::Unread, theme);

    let title_w = u16::try_from(Span::raw(&title).width()).unwrap_or(0);
    let all_w = u16::try_from(Span::raw(&all_label).width()).unwrap_or(0);
    let sep = " · ";
    let sep_w = u16::try_from(Span::raw(sep).width()).unwrap_or(0);
    let unread_w = u16::try_from(Span::raw(&unread_label).width()).unwrap_or(0);

    let (all, unread) = compute_tab_rects(area, (title_w, all_w, sep_w, unread_w));
    let mut regions = state.layout.get();
    regions.threads_tab_all = all;
    regions.threads_tab_unread = unread;
    state.layout.set(regions);

    let right_span = header_right_span(state);
    let left_w = usize::from(title_w + all_w + sep_w + unread_w);
    let right_w = right_span.as_ref().map_or(0, Span::width);
    let pad = usize::from(area.width)
        .saturating_sub(left_w + right_w + usize::from(right_w > 0))
        .max(1);

    let title_color = if focused { theme.accent } else { theme.text };
    let mut spans = vec![
        Span::styled(
            title,
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(all_label, all_style),
        Span::styled(sep, Style::default().fg(theme.text_muted)),
        Span::styled(unread_label, unread_style),
    ];
    if let Some(right) = right_span {
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(right);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub(super) fn tab_style(active: bool, theme: &kerm_tui::Theme) -> Style {
    if active {
        Style::default()
            .fg(theme.text)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default().fg(theme.text_muted)
    }
}

fn header_right_span(state: &AppState) -> Option<Span<'static>> {
    let inbox = &state.threads_view.inbox;
    let body_shows_loading = inbox.is_loading() && inbox.threads.is_empty();
    if state.is_threads_view_loading() && !body_shows_loading {
        let spin = state.spinner_glyph();
        return Some(Span::styled(
            format!("{spin} "),
            Style::default().fg(state.theme.accent),
        ));
    }
    if inbox.unread_threads_count == 0 {
        return None;
    }
    let key = state
        .keymap
        .threads
        .primary_key(ChatThreadsAction::MarkAllRead)?;
    Some(Span::styled(
        format!("{} ", t!("threads.mark_all_hint", key = key.as_str())),
        Style::default().fg(state.theme.text_muted),
    ))
}

/// Computes clickable hit-test [`Rect`]s for two adjacent header tabs `(left_tab, right_tab)`.
pub(super) fn compute_tab_rects(area: Rect, widths: (u16, u16, u16, u16)) -> (Rect, Rect) {
    let (title_w, first_w, sep_w, second_w) = widths;
    let first_x = area.x.saturating_add(title_w);
    let second_x = first_x.saturating_add(first_w).saturating_add(sep_w);
    let first = Rect {
        x: first_x,
        y: area.y,
        width: first_w.min(area.right().saturating_sub(first_x)),
        height: 1,
    };
    let second = Rect {
        x: second_x,
        y: area.y,
        width: second_w.min(area.right().saturating_sub(second_x)),
        height: 1,
    };
    (first, second)
}

/// Clamps a 2-row-per-item list hit-test [`Rect`] to the exact height occupied by rendered items,
/// preventing clicks on trailing blank rows (e.g. odd-height viewports) from activating off-screen
/// entries.
pub(super) fn clamped_two_row_list_rect(area: Rect, total_items: usize, offset: usize) -> Rect {
    let visible_items = total_items
        .saturating_sub(offset)
        .min(usize::from(area.height / 2));
    let rendered_height = u16::try_from(visible_items.saturating_mul(2))
        .unwrap_or(area.height)
        .min(area.height);
    Rect {
        height: rendered_height,
        ..area
    }
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &AppState, focused: bool) {
    let mut regions = state.layout.get();
    regions.threads_list = area;
    regions.threads_list_offset = 0;
    state.layout.set(regions);

    let tv = &state.threads_view;
    if tv.inbox.is_loading() && tv.inbox.threads.is_empty() {
        render_loading(frame, area, state);
        return;
    }
    if tv.inbox.threads.is_empty() {
        render_empty_list(frame, area, state);
        return;
    }

    let width = usize::from(area.width);
    let items: Vec<ListItem<'_>> = tv
        .inbox
        .threads
        .iter()
        .enumerate()
        .map(|(idx, summary)| {
            build_thread_row(summary, idx == tv.selected_index, focused, width, state)
        })
        .collect();

    let list = if focused {
        List::new(items).highlight_style(state.theme.selection_style())
    } else {
        List::new(items)
    };
    let mut list_state = ListState::default()
        .with_offset(tv.scroll_offset.get())
        .with_selected(Some(tv.selected_index));
    frame.render_stateful_widget(list, area, &mut list_state);
    let offset = list_state.offset();
    tv.scroll_offset.set(offset);

    let mut regions = state.layout.get();
    regions.threads_list = clamped_two_row_list_rect(area, tv.inbox.threads.len(), offset);
    regions.threads_list_offset = offset;
    state.layout.set(regions);
}

fn render_loading(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let spin = state.spinner_glyph();
    let line = Line::from(vec![
        Span::styled(
            format!("  {spin} "),
            Style::default().fg(state.theme.accent),
        ),
        Span::styled(
            t!("threads.loading").into_owned(),
            Style::default().fg(state.theme.text_muted),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_empty_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let muted = Style::default().fg(state.theme.text_muted);
    let lines = match state.threads_view.inbox.filter {
        ThreadsFilter::All => vec![
            Line::raw(""),
            Line::from(Span::styled(
                format!("  {}", t!("threads.empty_all")),
                muted,
            )),
        ],
        ThreadsFilter::Unread => {
            let mut lines = vec![
                Line::raw(""),
                Line::from(Span::styled(
                    format!("  {}", t!("threads.empty_unread")),
                    muted,
                )),
            ];
            if let Some(key) = pair_key(
                state
                    .keymap
                    .threads
                    .primary_key(ChatThreadsAction::MoveLeft),
                state
                    .keymap
                    .threads
                    .primary_key(ChatThreadsAction::MoveRight),
            ) {
                lines.push(Line::from(Span::styled(
                    format!("  {}", t!("threads.empty_unread_hint", key = key.as_str())),
                    muted.add_modifier(Modifier::DIM),
                )));
            }
            lines
        }
    };
    frame.render_widget(Paragraph::new(lines), area);
}
