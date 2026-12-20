//! Centered rounded active message reminders modal (`/reminders`).

use kerm_chat_core::reminders::ReminderEntry;
use kerm_tui::{render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    message_item::resolve_author, overlays::render_two_line_modal_rows, render_modal_footer,
    spinner_glyph,
};
use crate::{
    action::format_post_body_preview,
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    keymap::ChatMessagesAction,
    state::{AppState, RemindersModalState},
};

/// Renders the centered active reminders modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &RemindersModalState,
) {
    let width = area.width.saturating_sub(4).min(76);
    let height = area.height.saturating_sub(4).min(20);
    let title = if !modal.loading && !modal.entries.is_empty() {
        t!("reminders.modal_title_count", count = modal.entries.len()).into_owned()
    } else {
        t!("reminders.modal_title").into_owned()
    };
    let frame_areas = render_modal_frame(frame, area, (width, height), &title, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),    // body (loading / error / empty / rows)
            Constraint::Length(1), // footer keycaps
        ])
        .split(frame_areas.inner);

    render_body(frame, chunks[0], state, modal);
    render_footer(frame, chunks[1], state);
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &RemindersModalState) {
    if modal.loading {
        let spinner = spinner_glyph(state.spinner_frame);
        let msg = Line::from(Span::styled(
            format!("  {spinner} {}", t!("reminders.loading")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(msg), area);
        return;
    }

    if modal.entries.is_empty() {
        render_empty_or_error(frame, area, state, modal.error.as_deref());
        return;
    }

    let (list_area, error_area) = if modal.error.is_some() && area.height >= 4 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(2), Constraint::Length(1)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };

    render_two_line_modal_rows(
        frame,
        list_area,
        state,
        (&modal.entries, modal.selected),
        |lines, entry, is_selected, width| {
            let is_deleting = modal.deleting_id == Some(entry.id);
            append_reminder_item(lines, entry, (is_selected, is_deleting), width, state);
        },
    );

    if let (Some(err_area), Some(err)) = (error_area, &modal.error) {
        let clean = sanitize_terminal_text(err);
        let truncated = truncate_to_width(&clean, usize::from(err_area.width).saturating_sub(2));
        let err_line = Line::from(Span::styled(
            format!("  {truncated}"),
            Style::default().fg(state.theme.error),
        ));
        frame.render_widget(Paragraph::new(err_line), err_area);
    }
}

fn render_empty_or_error(frame: &mut Frame<'_>, area: Rect, state: &AppState, error: Option<&str>) {
    let line = error.map_or_else(
        || {
            let remind_key = state
                .keymap
                .messages
                .primary_key(ChatMessagesAction::Remind)
                .unwrap_or_else(|| "m".to_owned());
            let empty = t!("reminders.empty_hint", key = remind_key.as_str());
            Line::from(Span::styled(
                format!("  {empty}"),
                Style::default().fg(state.theme.text_muted),
            ))
        },
        |err| {
            Line::from(Span::styled(
                format!("  {}", sanitize_terminal_text(err)),
                Style::default().fg(state.theme.error),
            ))
        },
    );
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
}

fn append_reminder_item(
    out: &mut Vec<Line<'static>>,
    entry: &ReminderEntry,
    (selected, deleting): (bool, bool),
    width: usize,
    state: &AppState,
) {
    let budget = width.saturating_sub(2);
    let header_text = truncate_to_width(&build_reminder_header(entry, deleting, state), budget);
    let (preview_text, is_unavailable) = entry.post.as_ref().map_or_else(
        || {
            (
                truncate_to_width(&t!("reminders.post_unavailable_inline"), budget),
                true,
            )
        },
        |post| {
            (
                truncate_to_width(&format_post_body_preview(post), budget),
                false,
            )
        },
    );

    let theme = &state.theme;
    if selected {
        let sel = theme.selection_style();
        let preview_style = if is_unavailable {
            sel.add_modifier(Modifier::ITALIC)
        } else {
            sel
        };
        out.push(Line::from(vec![
            Span::styled("▎ ", sel.add_modifier(Modifier::BOLD)),
            Span::styled(header_text, sel.add_modifier(Modifier::BOLD)),
        ]));
        out.push(Line::from(vec![
            Span::styled("  ", sel),
            Span::styled(preview_text, preview_style),
        ]));
    } else {
        let preview_style = if is_unavailable {
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC)
        } else {
            Style::default().fg(theme.text)
        };
        out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(header_text, Style::default().fg(theme.text_muted)),
        ]));
        out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(preview_text, preview_style),
        ]));
    }
}

fn build_reminder_header(entry: &ReminderEntry, deleting: bool, state: &AppState) -> String {
    let due = entry
        .planned_at_ms
        .and_then(|ms| u64::try_from(ms).ok())
        .map_or_else(
            || sanitize_terminal_text(&entry.planned_at_raw),
            format_scheduled_timestamp,
        );
    let mut parts = vec![due];
    if let Some(post) = &entry.post {
        let channel = sanitize_terminal_text(&state.channel_display_target(post.channel_id));
        if !channel.is_empty() {
            parts.push(channel);
        }
        let author = resolve_author(post, state).name;
        if !author.is_empty() {
            parts.push(author);
        }
    }
    let mut header = parts.join("  ·  ");
    if deleting {
        header.push_str("  ");
        header.push_str(spinner_glyph(state.spinner_frame));
    }
    header
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let select = t!("reminders.footer_select");
    let open = t!("reminders.footer_open");
    let cancel = t!("reminders.footer_cancel");
    let close = t!("help_modal.close");
    render_modal_footer(
        frame,
        area,
        &[
            ("↑↓", &select),
            ("↵/o", &open),
            ("d", &cancel),
            ("Esc", &close),
        ],
        state,
    );
}
