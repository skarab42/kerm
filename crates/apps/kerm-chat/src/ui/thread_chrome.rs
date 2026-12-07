//! Thread panel chrome: header bar, close button hit-rect, and dedicated reply composer.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{render_horizontal_divider, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane, ThreadState},
};

/// Renders the thread header bar, optional scroll badge, close button, and focus divider.
pub(super) fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    is_narrow: bool,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let hint = if is_narrow {
        t!("thread.back_hint").into_owned()
    } else {
        t!("thread.close_hint").into_owned()
    };
    let scroll_badge = (thread.stream.scroll_from_bottom > 0).then(|| {
        t!(
            "messages.scroll_badge",
            lines = thread.stream.scroll_from_bottom
        )
        .into_owned()
    });
    let right_text = scroll_badge
        .as_deref()
        .map_or_else(|| hint.clone(), |badge| format!("{badge}  {hint}"));
    let title = build_header_title(state, thread, is_narrow);
    let right_w = Span::raw(&right_text).width();
    let max_left = usize::from(rows[0].width).saturating_sub(right_w + 4);
    let trimmed_left = truncate_to_width(&title, max_left);
    let left_w = Span::raw(&trimmed_left).width();
    let pad = usize::from(rows[0].width).saturating_sub(left_w + right_w + 3);

    let mut header_spans = vec![
        Span::styled(
            format!("  {trimmed_left}"),
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
    ];
    if let Some(badge) = scroll_badge {
        header_spans.push(Span::styled(
            format!("{badge}  "),
            Style::default()
                .fg(state.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
    }
    record_thread_close_btn(state, rows[0], &hint);
    header_spans.push(Span::styled(
        hint,
        Style::default().fg(state.theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(Line::from(header_spans)), rows[0]);

    let stream_focused = state.focus == FocusPane::ThreadMessages;
    render_horizontal_divider(frame, rows[1], &state.theme, stream_focused);
}

fn record_thread_close_btn(state: &AppState, header_row: Rect, hint: &str) {
    let hint_w = u16::try_from(Span::raw(hint).width()).unwrap_or(0);
    let close_x = header_row.right().saturating_sub(hint_w.saturating_add(1));
    let mut regions = state.layout.get();
    regions.thread_close_btn = Rect::new(close_x, header_row.y, hint_w, 1);
    state.layout.set(regions);
}

fn build_header_title(state: &AppState, thread: &ThreadState, is_narrow: bool) -> String {
    let thread_word = t!("thread.title");
    if is_narrow {
        let ch = state.active_channel().map_or_else(
            || "#".to_owned(),
            |entry| sanitize_terminal_text(&entry.display_target()),
        );
        format!("← {ch} / {thread_word}")
    } else {
        let count = thread.reply_count();
        if count == 0 {
            format!("↳ {thread_word}")
        } else {
            let suffix = format_replies_label(count);
            format!("↳ {thread_word} · {suffix}")
        }
    }
}

/// Formats the localized singular/plural reply count label.
pub(super) fn format_replies_label(count: usize) -> String {
    if count == 1 {
        t!("thread.replies_one").into_owned()
    } else {
        t!("thread.replies_many", count = count).into_owned()
    }
}

/// Renders the dedicated thread reply composer input.
pub(super) fn render_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    focused: bool,
) {
    let inner = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(2).max(1),
    );
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(inner);
    let prompt_color = if focused {
        state.theme.accent
    } else {
        state.theme.text_muted
    };
    let prompt = Line::from(Span::styled(
        "  ❯ ",
        Style::default()
            .fg(prompt_color)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(&thread.composer, cols[1]);
}
