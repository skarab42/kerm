//! Sidebar list item builders for pinned Threads entry, section headers, drafts, and channels/DMs.

use kerm_chat_api::models::channel::ChannelType;
use kerm_tui::{Theme, format_inline_text};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};
use rust_i18n::t;

use super::sidebar::{UnreadBadge, resolve_unread_badge, truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{
        AppState, ChannelEntry, DraftEntry, MainView, SidebarHeader, SidebarRow, channel_kind_glyph,
    },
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
        SidebarRow::ThreadsView => {
            build_threads_view_item(is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Header(header) => {
            build_header_item(header, is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Draft(entry) => {
            build_draft_item(entry, is_selected, sidebar_focused, width, state)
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

    let title = sanitize_terminal_text(&crate::i18n::format_sidebar_section_title(&header.title));
    let raw_label = if header.collapsed {
        format!("{title} ({})", header.item_count)
    } else {
        title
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

fn is_draft_active(state: &AppState, entry: &DraftEntry) -> bool {
    let Some(root_id) = entry.root_id else {
        return state.active_channel_id == Some(entry.channel_id);
    };
    state.thread.as_deref().is_some_and(|t| {
        t.session.channel_id == entry.channel_id && t.session.root_post_id == root_id
    })
}

fn build_draft_item<'a>(
    entry: &'a DraftEntry,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = is_draft_active(state, entry);
    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };
    let prefix = if entry.root_id.is_some() {
        "✎ ↳ "
    } else {
        "✎ "
    };
    let left_prefix_w = 2 + Span::raw(prefix).width();
    let max_label_w = width.saturating_sub(left_prefix_w + 1);
    let target = state
        .channel_entries
        .iter()
        .find(|ch| ch.channel.id == entry.channel_id)
        .map(ChannelEntry::display_target);
    let preview = format_inline_text(&entry.message);
    let raw = target.map_or_else(
        || preview.trim().to_owned(),
        |ch| format!("{}: {}", sanitize_terminal_text(&ch), preview.trim()),
    );
    let label = truncate_to_width(&raw, max_label_w);
    let fg = if is_active {
        state.theme.accent
    } else {
        state.theme.text
    };
    ListItem::new(Line::from(vec![
        bar,
        Span::styled(prefix, Style::default().fg(state.theme.accent_secondary)),
        Span::styled(label, Style::default().fg(fg)),
    ]))
}

fn build_threads_view_item<'a>(
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = state.main_view == MainView::Threads;
    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };
    let inbox = &state.threads_view.inbox;
    let badge = if inbox.unread_threads_mentions > 0 {
        Some(UnreadBadge::Mention(inbox.unread_threads_mentions))
    } else if inbox.unread_threads_count > 0 {
        Some(UnreadBadge::Unread(inbox.unread_threads_count))
    } else {
        None
    };
    let badge_span = badge.map(|b| build_sidebar_badge(b, &state.theme));
    let prefix = "↳ ";
    let left_prefix_w = 2 + Span::raw(prefix).width();
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let trailing_pad = usize::from(badge_w > 0);
    let min_gap = usize::from(badge_w > 0);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + min_gap + trailing_pad);
    let label = truncate_to_width(&t!("sidebar.threads"), max_label_w);
    let label_w = Span::raw(&label).width();

    let fg = if is_active {
        state.theme.accent
    } else {
        state.theme.text
    };
    let mut name_style = Style::default().fg(fg);
    if is_active || badge.is_some() {
        name_style = name_style.add_modifier(Modifier::BOLD);
    }
    let prefix_fg = if is_active {
        state.theme.accent
    } else {
        state.theme.accent_secondary
    };

    let mut spans = vec![
        bar,
        Span::styled(prefix, Style::default().fg(prefix_fg)),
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

fn build_channel_item<'a>(
    entry: &'a ChannelEntry,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active =
        state.main_view == MainView::Channel && state.active_channel_id == Some(entry.channel.id);
    let (prefix, prefix_color) = channel_prefix(entry, &state.theme);

    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };

    let name_style = channel_name_style(
        entry,
        is_active,
        is_selected && sidebar_focused,
        &state.theme,
    );

    let badge_span = resolve_unread_badge(entry).map(|b| build_sidebar_badge(b, &state.theme));
    let has_draft = state.has_channel_draft(entry.channel.id);
    let draft_span =
        has_draft.then(|| Span::styled(" ✎", Style::default().fg(state.theme.accent_secondary)));
    let prefix_str = format!("{prefix} ");
    let left_prefix_w = 2 + Span::raw(&prefix_str).width();
    let draft_w = draft_span.as_ref().map_or(0, Span::width);
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let trailing_pad = usize::from(badge_w > 0);
    let min_gap = usize::from(badge_w > 0);
    let max_label_w =
        width.saturating_sub(left_prefix_w + draft_w + badge_w + min_gap + trailing_pad);
    let label = truncate_to_width(&sanitize_terminal_text(&entry.label), max_label_w);
    let label_w = Span::raw(&label).width();

    let mut spans = vec![
        bar,
        Span::styled(prefix_str, Style::default().fg(prefix_color)),
        Span::styled(label, name_style),
    ];
    if let Some(draft) = draft_span {
        spans.push(draft);
    }
    if let Some(span) = badge_span {
        let gap = width
            .saturating_sub(left_prefix_w + label_w + draft_w + badge_w + trailing_pad)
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

fn channel_name_style(
    entry: &ChannelEntry,
    is_active: bool,
    is_focused_selection: bool,
    theme: &Theme,
) -> Style {
    let fg = if is_active {
        theme.accent
    } else if entry.muted && !is_focused_selection {
        theme.text_muted
    } else {
        theme.text
    };
    let highlight_unread = if entry.muted {
        crate::state::effective_mention_count(&entry.unread) > 0
    } else {
        entry.unread.has_unread
    };
    let mut style = Style::default().fg(fg);
    if highlight_unread || is_active {
        style = style.add_modifier(Modifier::BOLD);
    }
    style
}

const fn channel_prefix(entry: &ChannelEntry, theme: &Theme) -> (&'static str, Color) {
    if matches!(entry.channel.kind, ChannelType::Direct) {
        return crate::ui::presence_dot(entry.peer_status.as_ref(), theme);
    }
    let color = if entry.muted {
        theme.text_muted
    } else {
        match entry.channel.kind {
            ChannelType::Private | ChannelType::Group => theme.accent_secondary,
            ChannelType::Public | ChannelType::Direct => theme.text_muted,
        }
    };
    (channel_kind_glyph(entry.channel.kind), color)
}
