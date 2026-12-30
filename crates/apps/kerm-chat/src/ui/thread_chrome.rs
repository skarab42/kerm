//! Thread panel chrome: header bar, close button hit-rect, and dedicated reply composer.

use kerm_tui::CommonGlobalAction;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{messages_header::format_scroll_badge, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane, Overlay, ThreadState},
};

/// Renders the aligned thread header bar, optional scroll badge, close button, and focus divider.
pub(super) fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    is_narrow: bool,
) {
    let focused = state.focus == FocusPane::ThreadMessages && state.overlay == Overlay::None;
    let text_row = prepare_header_row(frame, area, state, is_narrow, focused);
    let hint = thread_close_hint(state, is_narrow);
    let scroll = thread.stream.scroll_from_bottom.get();
    let scroll_badge = (scroll > 0).then(|| format_scroll_badge(state, scroll));
    let right_text = scroll_badge
        .as_deref()
        .map_or_else(|| hint.clone(), |badge| format!("{badge}  {hint}"));
    let title = build_header_title(state, thread, is_narrow);
    let right_w = Span::raw(&right_text).width();
    let max_left = usize::from(text_row.width).saturating_sub(right_w + 4);
    let trimmed_left = truncate_to_width(&title, max_left);
    let left_w = Span::raw(&trimmed_left).width();
    let pad = usize::from(text_row.width).saturating_sub(left_w + right_w + 3);

    let title_color = if focused {
        state.theme.accent
    } else {
        state.theme.text
    };
    let mut header_spans = vec![
        Span::styled(
            format!("  {trimmed_left}"),
            Style::default()
                .fg(title_color)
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
    record_thread_close_btn(state, text_row, &hint);
    header_spans.push(Span::styled(
        hint,
        Style::default().fg(state.theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(Line::from(header_spans)), text_row);
}

fn thread_close_hint(state: &AppState, is_narrow: bool) -> String {
    let (with_key, without_key) = if is_narrow {
        ("thread.back_hint", "thread.back_hint_no_key")
    } else {
        ("thread.close_hint", "thread.close_hint_no_key")
    };
    state
        .keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .map_or_else(
            || t!(without_key).into_owned(),
            |key| t!(with_key, key = key.as_str()).into_owned(),
        )
}

fn prepare_header_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    is_narrow: bool,
    focused: bool,
) -> Rect {
    let bg = if is_narrow {
        state.theme.surface_input
    } else {
        state.theme.surface_elevated
    };
    kerm_tui::prepare_pane_header(frame, area, bg, focused, &state.theme)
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
        let ch = state
            .active_channel_display_target()
            .map_or_else(|| "#".to_owned(), |target| sanitize_terminal_text(&target));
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

/// Renders the dedicated thread reply composer input with inline ghost completion.
pub(super) fn render_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    completions: &[crate::command::SlashCompletion],
) {
    let focused = state.is_thread_composer_focused();
    let textarea_area =
        kerm_tui::render_open_composer(frame, area, focused, &thread.composer, &state.theme);
    kerm_tui::render_ghost_text(
        frame,
        textarea_area,
        &thread.composer,
        completions,
        &state.theme,
    );
}
