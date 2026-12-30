//! Row builders for the dedicated Drafts & Scheduled view.

use kerm_chat_api::models::post::PostPriority;
use kerm_tui::{Theme, format_inline_text};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};
use rust_i18n::t;
use uuid::Uuid;

use super::super::{message_item::build_priority_badge, sidebar::truncate_to_width};
use crate::{
    format::{format_hhmm, format_scheduled_timestamp, sanitize_terminal_text},
    state::{AppState, DraftEntry, ScheduledPostEntry},
};

pub(super) fn build_draft_row(
    draft: &DraftEntry,
    selected: bool,
    focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'static> {
    let theme = &state.theme;
    let bar = selection_bar(selected, focused, theme);
    let target = resolve_target_label(state, draft.channel_id, draft.root_id);
    let ts = if draft.update_at > 0 {
        format_hhmm(draft.update_at)
    } else {
        String::new()
    };
    let header_line = build_row_header(
        RowHeaderSpec {
            bar: bar.clone(),
            glyph: "✎ ",
            target: &target,
            priority: draft.priority.as_ref(),
            err_badge: None,
            timestamp: &ts,
        },
        (selected, focused, width),
        theme,
    );

    let preview_raw = format_inline_text(&draft.message);
    let preview_trimmed = preview_raw.trim();
    let preview_text = if draft.delete_failed {
        let warn = state
            .keymap
            .drafts
            .primary_key(crate::keymap::ChatDraftsAction::Delete)
            .map_or_else(
                || t!("drafts_view.delete_failed_badge_no_key").into_owned(),
                |key| t!("drafts_view.delete_failed_badge", key = key.as_str()).into_owned(),
            );
        format!("[{warn}] {preview_trimmed}")
    } else {
        preview_trimmed.to_owned()
    };
    let preview = truncate_to_width(&preview_text, width.saturating_sub(8));
    let preview_style = if draft.delete_failed {
        Style::default().fg(theme.error)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let body_line = Line::from(vec![
        bar,
        Span::raw("  "),
        Span::styled(preview, preview_style),
    ]);
    ListItem::new(vec![header_line, body_line])
}

pub(super) fn build_scheduled_row(
    entry: &ScheduledPostEntry,
    selected: bool,
    focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'static> {
    let theme = &state.theme;
    let bar = selection_bar(selected, focused, theme);
    let target = resolve_target_label(state, entry.channel_id, entry.root_id);
    let err_badge = entry.has_error().then(|| {
        let clean_code = sanitize_terminal_text(&entry.error_code);
        t!("drafts_view.error_badge", code = clean_code.as_str()).into_owned()
    });
    let ts = format_scheduled_timestamp(entry.scheduled_at);
    let header_line = build_row_header(
        RowHeaderSpec {
            bar: bar.clone(),
            glyph: "◷ ",
            target: &target,
            priority: entry.priority.as_ref(),
            err_badge: err_badge.as_deref(),
            timestamp: &ts,
        },
        (selected, focused, width),
        theme,
    );

    let preview_raw = format_inline_text(&entry.message);
    let preview_trimmed = preview_raw.trim();
    let preview_full = if entry.file_ids.is_empty() {
        preview_trimmed.to_owned()
    } else {
        let count = entry.file_ids.len();
        let attach_tag = t!("drafts_view.attachments_count", count = count);
        if preview_trimmed.is_empty() {
            format!("📎 {attach_tag}")
        } else {
            format!("{preview_trimmed}  📎 {attach_tag}")
        }
    };
    let preview = truncate_to_width(&preview_full, width.saturating_sub(8));
    let body_line = Line::from(vec![
        bar,
        Span::raw("  "),
        Span::styled(preview, Style::default().fg(theme.text_muted)),
    ]);
    ListItem::new(vec![header_line, body_line])
}

struct RowHeaderSpec<'a> {
    bar: Span<'static>,
    glyph: &'static str,
    target: &'a str,
    priority: Option<&'a PostPriority>,
    err_badge: Option<&'a str>,
    timestamp: &'a str,
}

fn build_row_priority_spans(priority: Option<&PostPriority>, theme: &Theme) -> Vec<Span<'static>> {
    let Some(priority) = priority else {
        return Vec::new();
    };
    let Some(pill) = build_priority_badge(priority.priority, theme) else {
        return Vec::new();
    };
    let mut spans = vec![Span::raw(" "), pill];
    if priority.requested_ack {
        spans.push(Span::styled(
            " ✓",
            Style::default().fg(theme.accent_secondary),
        ));
    }
    spans
}

fn build_row_header(
    spec: RowHeaderSpec<'_>,
    (selected, focused, width): (bool, bool, usize),
    theme: &Theme,
) -> Line<'static> {
    let glyph_w = Span::raw(spec.glyph).width();
    let ts_w = Span::raw(spec.timestamp).width();
    let priority_spans = build_row_priority_spans(spec.priority, theme);
    let priority_w: usize = priority_spans.iter().map(Span::width).sum();
    let err_str = spec.err_badge.map(|b| format!(" [{b}]"));
    let err_w = err_str.as_deref().map_or(0, |s| Span::raw(s).width());
    let max_target_w = width.saturating_sub(4 + glyph_w + priority_w + err_w + ts_w + 4);
    let label = truncate_to_width(&sanitize_terminal_text(spec.target), max_target_w);
    let label_w = Span::raw(&label).width();
    let pad = width
        .saturating_sub(4 + glyph_w + label_w + priority_w + err_w + ts_w + 2)
        .max(1);

    let title_style = if selected && focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    };
    let mut spans = vec![
        spec.bar,
        Span::styled(spec.glyph, Style::default().fg(theme.accent_secondary)),
        Span::styled(label, title_style),
    ];
    spans.extend(priority_spans);
    if let Some(err) = err_str {
        spans.push(Span::styled(
            err,
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if !spec.timestamp.is_empty() {
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(
            spec.timestamp.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

fn selection_bar(selected: bool, focused: bool, theme: &Theme) -> Span<'static> {
    if selected && focused {
        Span::styled("  ┃ ", Style::default().fg(theme.accent))
    } else if selected {
        Span::styled("  ▎ ", Style::default().fg(theme.text_muted))
    } else {
        Span::raw("    ")
    }
}

fn resolve_target_label(state: &AppState, channel_id: Uuid, root_id: Option<Uuid>) -> String {
    let base = state
        .channel_entries
        .iter()
        .find(|ch| ch.channel.id == channel_id)
        .map_or_else(
            || t!("drafts_view.unknown_channel").into_owned(),
            crate::state::ChannelEntry::display_target,
        );
    if root_id.is_some() {
        format!("↳ {base} ({})", t!("drafts_view.thread_suffix"))
    } else {
        base
    }
}
