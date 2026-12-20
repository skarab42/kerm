//! Sidebar list item builders for pinned view entries, section headers, and channels/DMs.

use kerm_chat_api::models::channel::ChannelType;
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
    state::{AppState, ChannelEntry, MainView, SidebarHeader, SidebarRow, channel_kind_glyph},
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
        SidebarRow::DraftsView => {
            build_drafts_view_item(is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Header(header) => {
            build_header_item(header, is_selected, sidebar_focused, width, state)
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
    let focused_selection = is_selected && sidebar_focused;
    let bar = selection_bar(focused_selection, &state.theme);
    let chevron = if header.collapsed { "▸ " } else { "▾ " };
    let badge_span = collapsed_header_badge(header, &state.theme);
    let muted_span = header
        .muted
        .then(|| Span::styled(" 🔇", Style::default().fg(state.theme.text_muted)));

    let title = sanitize_terminal_text(&crate::i18n::format_sidebar_section_title(&header.title));
    let raw_label = if header.collapsed {
        format!("{title} ({})", header.item_count)
    } else {
        title
    };
    let left_prefix_w = 2 + Span::raw(chevron).width();
    let muted_w = muted_span.as_ref().map_or(0, Span::width);
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let max_label_w =
        width.saturating_sub(left_prefix_w + muted_w + badge_w + usize::from(badge_w > 0) + 1);
    let label = truncate_to_width(&raw_label, max_label_w);
    let label_w = Span::raw(&label).width();
    let label_fg = if focused_selection {
        state.theme.text
    } else {
        state.theme.text_muted
    };
    let label_style =
        Style::new()
            .fg(label_fg)
            .add_modifier(if header.muted && !focused_selection {
                Modifier::DIM
            } else {
                Modifier::BOLD
            });

    let mut spans = vec![
        bar,
        Span::styled(chevron, Style::default().fg(state.theme.text_muted)),
        Span::styled(label, label_style),
    ];
    if let Some(muted) = muted_span {
        spans.push(muted);
    }
    if let Some(badge) = badge_span {
        let pad = width
            .saturating_sub(left_prefix_w + label_w + muted_w + badge_w + 1)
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

struct PinnedViewSpec<'a> {
    prefix: &'static str,
    label: &'a str,
    is_active: bool,
    bold_label: bool,
    badge: Option<Span<'static>>,
}

fn build_threads_view_item<'a>(
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let inbox = &state.threads_view.inbox;
    let badge = if inbox.unread_threads_mentions > 0 {
        Some(UnreadBadge::Mention(inbox.unread_threads_mentions))
    } else if inbox.unread_threads_count > 0 {
        Some(UnreadBadge::Unread(inbox.unread_threads_count))
    } else {
        None
    };
    let title = t!("sidebar.threads");
    build_pinned_view_item(
        &PinnedViewSpec {
            prefix: "↳ ",
            label: &title,
            is_active: state.main_view == MainView::Threads,
            bold_label: badge.is_some(),
            badge: badge.map(|b| build_sidebar_badge(b, &state.theme)),
        },
        (is_selected, sidebar_focused, width),
        &state.theme,
    )
}

fn build_drafts_view_item<'a>(
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let count = state.total_drafts_and_scheduled_count();
    let badge = (count > 0).then(|| {
        Span::styled(
            format!("{count}"),
            Style::default()
                .fg(state.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        )
    });
    let title = t!("sidebar.drafts");
    build_pinned_view_item(
        &PinnedViewSpec {
            prefix: "✎ ",
            label: &title,
            is_active: state.main_view == MainView::Drafts,
            bold_label: false,
            badge,
        },
        (is_selected, sidebar_focused, width),
        &state.theme,
    )
}

fn build_pinned_view_item<'a>(
    spec: &PinnedViewSpec<'_>,
    (is_selected, sidebar_focused, width): (bool, bool, usize),
    theme: &Theme,
) -> ListItem<'a> {
    let bar = selection_bar(spec.is_active || (is_selected && sidebar_focused), theme);
    let left_prefix_w = 2 + Span::raw(spec.prefix).width();
    let badge_w = spec.badge.as_ref().map_or(0, Span::width);
    let trailing_pad = usize::from(badge_w > 0);
    let min_gap = usize::from(badge_w > 0);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + min_gap + trailing_pad);
    let label = truncate_to_width(spec.label, max_label_w);
    let label_w = Span::raw(&label).width();

    let fg = if spec.is_active {
        theme.accent
    } else {
        theme.text
    };
    let mut name_style = Style::default().fg(fg);
    if spec.is_active || spec.bold_label {
        name_style = name_style.add_modifier(Modifier::BOLD);
    }
    let prefix_fg = if spec.is_active {
        theme.accent
    } else {
        theme.accent_secondary
    };

    let mut spans = vec![
        bar,
        Span::styled(spec.prefix, Style::default().fg(prefix_fg)),
        Span::styled(label, name_style),
    ];
    if let Some(span) = &spec.badge {
        let gap = width
            .saturating_sub(left_prefix_w + label_w + badge_w + trailing_pad)
            .max(1);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(span.clone());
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

    let bar = selection_bar(is_active || (is_selected && sidebar_focused), &state.theme);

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

fn selection_bar(active: bool, theme: &Theme) -> Span<'static> {
    if active {
        Span::styled("▎ ", Style::new().fg(theme.accent))
    } else {
        Span::raw("  ")
    }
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
