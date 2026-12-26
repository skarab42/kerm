//! Sidebar list item builders for pinned view entries, section headers, pagination, and channels.

mod channel;
mod header;

use kerm_chat_core::sidebar::{SidebarMoveSession, SidebarMoveTarget, category_matches_section_id};
use kerm_tui::Theme;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};
use rust_i18n::t;

use self::{channel::build_channel_item, header::build_header_item};
use super::sidebar::{UnreadBadge, truncate_to_width};
use crate::state::{AppState, MainView, SidebarRow};

/// Builds a rendered Ratatui [`ListItem`] for a single [`SidebarRow`].
pub(super) fn build_row_item<'a>(
    row: &'a SidebarRow,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let grabbed = is_grabbed_row(row, state);
    match row {
        SidebarRow::ThreadsView => {
            build_threads_view_item(is_selected, sidebar_focused, width, state)
        }
        SidebarRow::DraftsView => {
            build_drafts_view_item(is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Header(header) => build_header_item(
            header,
            (is_selected && sidebar_focused, grabbed),
            width,
            state,
        ),
        SidebarRow::Channel(entry) => build_channel_item(
            entry,
            (is_selected && sidebar_focused, grabbed),
            width,
            state,
        ),
        SidebarRow::ShowMore { remaining, .. } => {
            build_show_more_item(*remaining, is_selected, sidebar_focused, width, state)
        }
    }
}

fn is_grabbed_row(row: &SidebarRow, state: &AppState) -> bool {
    let Some(target) = state.sidebar_move.as_ref().map(SidebarMoveSession::target) else {
        return false;
    };
    match (row, target) {
        (SidebarRow::Header(header), SidebarMoveTarget::Category { category_id }) => state
            .categories
            .iter()
            .any(|c| c.id == *category_id && category_matches_section_id(c, &header.id)),
        (SidebarRow::Channel(entry), SidebarMoveTarget::Channel { channel_id, .. }) => {
            entry.channel.id == *channel_id
        }
        _ => false,
    }
}

fn build_show_more_item<'a>(
    remaining: usize,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let focused_selection = is_selected && sidebar_focused;
    let bar = selection_bar(focused_selection, &state.theme);
    let prefix = "  ▾ ";
    let left_prefix_w = 2 + Span::raw(prefix).width();
    let max_label_w = width.saturating_sub(left_prefix_w + 1);
    let raw_label = t!("sidebar.show_more", count = remaining);
    let label = truncate_to_width(&raw_label, max_label_w);
    let label_fg = if focused_selection {
        state.theme.text
    } else {
        state.theme.text_muted
    };
    ListItem::new(Line::from(vec![
        bar,
        Span::styled(prefix, Style::default().fg(state.theme.text_muted)),
        Span::styled(label, Style::default().fg(label_fg)),
    ]))
}

pub(super) fn wrap_grabbed_item(
    item: ListItem<'_>,
    grabbed: bool,
    badge_style: Style,
) -> ListItem<'_> {
    if grabbed {
        item.style(badge_style)
    } else {
        item
    }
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

fn selection_bar(active: bool, theme: &Theme) -> Span<'static> {
    if active {
        Span::styled("▎ ", Style::new().fg(theme.accent))
    } else {
        Span::raw("  ")
    }
}

fn grabbed_or_fg_span(
    text: &'static str,
    grabbed: bool,
    badge_style: Style,
    normal_fg: Color,
) -> Span<'static> {
    Span::styled(
        text,
        if grabbed {
            badge_style
        } else {
            Style::default().fg(normal_fg)
        },
    )
}
