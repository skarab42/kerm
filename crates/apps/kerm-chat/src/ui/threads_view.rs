//! Dedicated Threads view (`All` / `Unread`) list pane and empty detail placeholder.

mod rows;

use kerm_tui::render_horizontal_divider;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use rust_i18n::t;

use self::rows::build_thread_row;
use super::{composer::render_banner_if_present, spinner_glyph};
use crate::state::{AppState, FocusPane, ThreadsFilter};

/// Renders the dedicated Threads list column (header with `All` / `Unread` tabs + 2-line thread rows).
pub(crate) fn render_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header + tab strip
            Constraint::Length(1), // focus horizontal rule
            Constraint::Min(3),    // thread list or empty state
            Constraint::Length(1), // bottom slot for toast banner
        ])
        .split(area);

    render_header(frame, sections[0], state);
    render_horizontal_divider(
        frame,
        sections[1],
        &state.theme,
        state.focus == FocusPane::ThreadsList,
    );
    render_body(frame, sections[2], state);
    render_banner_if_present(frame, sections[2], sections[3], sections[3].y, state);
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

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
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

    record_tab_rects(state, area, (title_w, all_w, sep_w, unread_w));

    let right_span = header_right_span(state);
    let left_w = usize::from(title_w + all_w + sep_w + unread_w);
    let right_w = right_span.as_ref().map_or(0, Span::width);
    let pad = usize::from(area.width)
        .saturating_sub(left_w + right_w + usize::from(right_w > 0))
        .max(1);

    let mut spans = vec![
        Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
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

fn tab_style(active: bool, theme: &kerm_tui::Theme) -> Style {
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
        let spin = spinner_glyph(state.spinner_frame);
        return Some(Span::styled(
            format!("{spin} "),
            Style::default().fg(state.theme.accent),
        ));
    }
    if inbox.unread_threads_count == 0 {
        return None;
    }
    Some(Span::styled(
        format!("{} ", t!("threads.mark_all_hint")),
        Style::default().fg(state.theme.text_muted),
    ))
}

fn record_tab_rects(state: &AppState, area: Rect, widths: (u16, u16, u16, u16)) {
    let (title_w, all_w, sep_w, unread_w) = widths;
    let all_x = area.x.saturating_add(title_w);
    let unread_x = all_x.saturating_add(all_w).saturating_add(sep_w);
    let mut regions = state.layout.get();
    regions.threads_tab_all = Rect {
        x: all_x,
        y: area.y,
        width: all_w.min(area.right().saturating_sub(all_x)),
        height: 1,
    };
    regions.threads_tab_unread = Rect {
        x: unread_x,
        y: area.y,
        width: unread_w.min(area.right().saturating_sub(unread_x)),
        height: 1,
    };
    state.layout.set(regions);
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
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

    let focused = state.focus == FocusPane::ThreadsList;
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
    tv.scroll_offset.set(list_state.offset());

    let mut regions = state.layout.get();
    regions.threads_list_offset = list_state.offset();
    state.layout.set(regions);
}

fn render_loading(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let spin = spinner_glyph(state.spinner_frame);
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
        ThreadsFilter::Unread => vec![
            Line::raw(""),
            Line::from(Span::styled(
                format!("  {}", t!("threads.empty_unread")),
                muted,
            )),
            Line::from(Span::styled(
                format!("  {}", t!("threads.empty_unread_hint")),
                muted.add_modifier(Modifier::DIM),
            )),
        ],
    };
    frame.render_widget(Paragraph::new(lines), area);
}
