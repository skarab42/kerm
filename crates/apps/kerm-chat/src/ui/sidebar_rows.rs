//! Sidebar list item builders for section headers, unread threads, and channels/DMs.

use kerm_chat_api::models::{channel::ChannelType, thread::ThreadSummary};
use kerm_tui::Theme;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};
use rust_i18n::t;

use super::sidebar::{UnreadBadge, resolve_unread_badge, truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, SidebarHeader, SidebarRow, channel_kind_glyph},
};

/// Builds a rendered Ratatui [`ListItem`] for a single [`SidebarRow`].
pub(super) fn build_row_item<'a>(
    row: &'a SidebarRow,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    match row {
        SidebarRow::Spacer => ListItem::new(Line::raw("")),
        SidebarRow::Header(header) => {
            build_header_item(header, is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Thread(summary) => {
            build_thread_item(summary, is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Channel(entry) => {
            build_channel_item(entry, is_selected, sidebar_focused, width, state)
        }
    }
}

fn build_header_item<'a>(
    header: &'a SidebarHeader,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let bar = if is_selected && sidebar_focused {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };
    let chevron = if header.collapsed { "▸ " } else { "▾ " };
    let badge_span = collapsed_header_badge(header, &state.theme);

    let raw_label = if header.collapsed {
        format!("{} ({})", header.title, header.item_count)
    } else {
        header.title.clone()
    };
    let left_prefix_w = 2 + Span::raw(chevron).width();
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + usize::from(badge_w > 0) + 1);
    let label = truncate_to_width(&raw_label, max_label_w);
    let label_fg = if is_selected && sidebar_focused {
        state.theme.text
    } else {
        state.theme.text_muted
    };

    let mut spans = vec![
        bar,
        Span::styled(chevron, Style::default().fg(state.theme.text_muted)),
        Span::styled(
            label.clone(),
            Style::default().fg(label_fg).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(badge) = badge_span {
        let pad = width
            .saturating_sub(left_prefix_w + Span::raw(&label).width() + badge_w + 1)
            .max(1);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(badge);
    }
    ListItem::new(Line::from(spans))
}

fn collapsed_header_badge(header: &SidebarHeader, theme: &Theme) -> Option<Span<'static>> {
    if !header.collapsed {
        return None;
    }
    if header.unread_mentions > 0 {
        return Some(Span::styled(
            format!("@{}", header.unread_mentions),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    (header.unread_count > 0).then(|| {
        Span::styled(
            format!("• {}", header.unread_count),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        )
    })
}

fn build_thread_item<'a>(
    summary: &'a ThreadSummary,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = state
        .thread
        .as_deref()
        .is_some_and(|t| t.root_post_id == summary.id);
    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };

    let badge_span = Span::styled(
        if summary.unread_mentions > 0 {
            format!("@{}", summary.unread_mentions)
        } else {
            summary.unread_replies.max(1).to_string()
        },
        Style::default()
            .fg(state.theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    let left_prefix_w = 2 + Span::raw("↳ ").width();
    let badge_w = badge_span.width();
    let preview = thread_preview_label(summary, width.saturating_sub(left_prefix_w + badge_w + 2));
    let pad = width
        .saturating_sub(left_prefix_w + Span::raw(&preview).width() + badge_w + 1)
        .max(1);
    let fg = if is_active {
        state.theme.accent
    } else {
        state.theme.text
    };
    ListItem::new(Line::from(vec![
        bar,
        Span::styled("↳ ", Style::default().fg(state.theme.accent_secondary)),
        Span::styled(
            preview,
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
        badge_span,
    ]))
}

fn thread_preview_label(summary: &ThreadSummary, max_width: usize) -> String {
    let raw_text = if summary.post.message.trim().is_empty() {
        summary.post.attachment_summary().unwrap_or_default()
    } else {
        summary.post.message.clone()
    };
    let raw_preview = sanitize_terminal_text(&raw_text);
    if raw_preview.trim().is_empty() {
        t!("thread.title").into_owned()
    } else {
        truncate_to_width(raw_preview.trim(), max_width)
    }
}

fn build_channel_item<'a>(
    entry: &'a ChannelEntry,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = state.active_channel_id == Some(entry.channel.id);
    let (prefix, prefix_color) = channel_prefix(entry, &state.theme);

    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };

    let mut name_style = Style::default().fg(state.theme.text);
    if entry.unread.has_unread || is_active {
        name_style = name_style.add_modifier(Modifier::BOLD);
    }
    if is_active {
        name_style = name_style.fg(state.theme.accent);
    }

    let badge_span = resolve_unread_badge(entry).map(|b| build_sidebar_badge(b, &state.theme));
    let prefix_str = format!("{prefix} ");
    let left_prefix_w = 2 + Span::raw(&prefix_str).width();
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let trailing_pad = usize::from(badge_w > 0);
    let min_gap = usize::from(badge_w > 0);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + min_gap + trailing_pad);
    let label = truncate_to_width(&sanitize_terminal_text(&entry.label), max_label_w);
    let label_w = Span::raw(&label).width();

    let mut spans = vec![
        bar,
        Span::styled(prefix_str, Style::default().fg(prefix_color)),
        Span::styled(label, name_style),
    ];
    if let Some(span) = badge_span {
        let gap = width
            .saturating_sub(left_prefix_w + label_w + badge_w + trailing_pad)
            .max(1);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(span);
    }
    ListItem::new(Line::from(spans))
}

fn build_sidebar_badge(badge: UnreadBadge, theme: &Theme) -> Span<'static> {
    match badge {
        UnreadBadge::Mention(count) => Span::styled(
            format!("@{count}"),
            Style::default()
                .fg(theme.badge_mention)
                .add_modifier(Modifier::BOLD),
        ),
        UnreadBadge::Unread(count) => Span::styled(
            format!("{count}"),
            Style::default()
                .fg(theme.badge_unread)
                .add_modifier(Modifier::BOLD),
        ),
    }
}

const fn channel_prefix(entry: &ChannelEntry, theme: &Theme) -> (&'static str, Color) {
    let color = match entry.channel.kind {
        ChannelType::Public => theme.text_muted,
        ChannelType::Private | ChannelType::Group => theme.accent_secondary,
        ChannelType::Direct => return crate::ui::presence_dot(entry.peer_status.as_ref(), theme),
    };
    (channel_kind_glyph(entry.channel.kind), color)
}
