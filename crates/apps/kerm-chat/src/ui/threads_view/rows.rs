//! Two-line compact row builders for the dedicated Threads view list.

use kerm_chat_api::models::thread::ThreadSummary;
use kerm_tui::{format_inline_text, truncate_to_width};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};
use rust_i18n::t;

use crate::{
    format::{format_hhmm, sanitize_terminal_text},
    state::{AppState, ChannelEntry},
};

/// Builds a 2-line [`ListItem`] for a single [`ThreadSummary`] in the Threads list.
pub(super) fn build_thread_row<'a>(
    summary: &ThreadSummary,
    is_selected: bool,
    focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_open = state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.root_post_id == summary.id);
    let bar = if is_selected && focused {
        Span::styled("  ┃ ", Style::default().fg(state.theme.accent))
    } else if is_open || is_selected {
        Span::styled("  ▎ ", Style::default().fg(state.theme.accent_secondary))
    } else {
        Span::raw("    ")
    };

    let line1 = build_row_header_line(summary, bar.clone(), width, state);
    let line2 = build_row_preview_line(summary, bar, width, state);
    ListItem::new(vec![line1, line2])
}

fn build_row_header_line(
    summary: &ThreadSummary,
    bar: Span<'static>,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let theme = &state.theme;
    let unread_prefix = thread_unread_prefix(summary, theme);
    let author = resolve_author_name(state, summary.post.user_id);
    let nick_color = theme.nick_color(&author);
    let channel_label = resolve_channel_label(state, summary.post.channel_id);
    let ts_span = Span::styled(
        format_hhmm(summary.last_reply_at.max(summary.post.create_at)),
        Style::default().fg(theme.text_muted),
    );

    let prefix_w = 4 + unread_prefix.as_ref().map_or(0, Span::width);
    let ts_w = ts_span.width();
    let avail = width.saturating_sub(prefix_w + ts_w + 3);
    let author_str = truncate_to_width(&author, avail.min(24));
    let author_w = Span::raw(&author_str).width();
    let ch_avail = avail.saturating_sub(author_w + 1);
    let ch_str = if ch_avail > 2 {
        truncate_to_width(&channel_label, ch_avail)
    } else {
        String::new()
    };
    let ch_w = if ch_str.is_empty() {
        0
    } else {
        1 + Span::raw(&ch_str).width()
    };

    let mut spans = vec![bar];
    if let Some(badge) = unread_prefix {
        spans.push(badge);
    }
    spans.push(Span::styled(
        author_str,
        Style::default().fg(nick_color).add_modifier(Modifier::BOLD),
    ));
    if !ch_str.is_empty() {
        spans.push(Span::styled(
            format!(" {ch_str}"),
            Style::default().fg(theme.text_muted),
        ));
    }
    let pad = width
        .saturating_sub(prefix_w + author_w + ch_w + ts_w + 2)
        .max(1);
    spans.push(Span::raw(" ".repeat(pad)));
    spans.push(ts_span);
    Line::from(spans)
}

fn thread_unread_prefix(summary: &ThreadSummary, theme: &kerm_tui::Theme) -> Option<Span<'static>> {
    if summary.unread_mentions > 0 {
        Some(Span::styled(
            format!("@{} ", summary.unread_mentions),
            Style::default()
                .fg(theme.badge_mention)
                .add_modifier(Modifier::BOLD),
        ))
    } else if summary.unread_replies > 0 {
        Some(Span::styled(
            "● ",
            Style::default()
                .fg(theme.badge_unread)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        None
    }
}

fn build_row_preview_line(
    summary: &ThreadSummary,
    bar: Span<'static>,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let theme = &state.theme;
    let is_unread = summary.unread_replies > 0 || summary.unread_mentions > 0;
    let replies_text = format!(
        "↳ {}",
        t!("messages.replies_badge", count = summary.reply_count)
    );
    let unread_suffix = if summary.unread_replies > 0 {
        Some(Span::styled(
            format!(" +{}", summary.unread_replies),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        None
    };
    let replies_span = Span::styled(replies_text, Style::default().fg(theme.text_muted));
    let right_w = replies_span.width() + unread_suffix.as_ref().map_or(0, Span::width);

    let max_preview_w = width.saturating_sub(4 + right_w + 3);
    let preview = thread_preview_text(summary, max_preview_w);
    let preview_w = Span::raw(&preview).width();
    let preview_style = if is_unread {
        Style::default().fg(theme.text)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let pad = width.saturating_sub(4 + preview_w + right_w + 2).max(1);

    let mut spans = vec![
        bar,
        Span::styled(preview, preview_style),
        Span::raw(" ".repeat(pad)),
        replies_span,
    ];
    if let Some(extra) = unread_suffix {
        spans.push(extra);
    }
    Line::from(spans)
}

fn resolve_author_name(state: &AppState, user_id: uuid::Uuid) -> String {
    state
        .users
        .get(&user_id)
        .map(|u| sanitize_terminal_text(u.display_label()))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| t!("messages.unknown_author").into_owned())
}

fn resolve_channel_label(state: &AppState, channel_id: uuid::Uuid) -> String {
    state
        .channel_entries
        .iter()
        .find(|ch| ch.channel.id == channel_id)
        .map_or_default(|ch| sanitize_terminal_text(&ChannelEntry::display_target(ch)))
}

fn thread_preview_text(summary: &ThreadSummary, max_width: usize) -> String {
    let raw = if summary.post.message.trim().is_empty() {
        summary.post.attachment_summary().unwrap_or_default()
    } else {
        summary.post.message.clone()
    };
    let inline = format_inline_text(&raw);
    let trimmed = inline.trim();
    if trimmed.is_empty() {
        truncate_to_width(&t!("thread.title"), max_width)
    } else {
        truncate_to_width(trimmed, max_width)
    }
}
