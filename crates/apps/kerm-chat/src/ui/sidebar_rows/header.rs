//! Section header sidebar list item builder.

use kerm_tui::Theme;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};

use super::{grabbed_or_fg_span, selection_bar, wrap_grabbed_item};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, SidebarHeader},
    ui::sidebar::truncate_to_width,
};

/// Builds a rendered Ratatui [`ListItem`] for a collapsible sidebar section header row.
pub(super) fn build_header_item<'a>(
    header: &'a SidebarHeader,
    (focused_selection, grabbed): (bool, bool),
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let badge_style = state.theme.badge_style(state.theme.accent);
    let (bar, chevron, chevron_style, label_style) =
        header_row_chrome(header, grabbed, focused_selection, &state.theme);
    let badge_span = collapsed_header_badge(header, &state.theme, grabbed);
    let muted_span = header
        .muted
        .then(|| grabbed_or_fg_span(" 🔇", grabbed, badge_style, state.theme.text_muted));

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

    let mut spans = vec![
        bar,
        Span::styled(chevron, chevron_style),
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
    wrap_grabbed_item(ListItem::new(Line::from(spans)), grabbed, badge_style)
}

fn header_row_chrome(
    header: &SidebarHeader,
    grabbed: bool,
    focused_selection: bool,
    theme: &Theme,
) -> (Span<'static>, &'static str, Style, Style) {
    if grabbed {
        let style = theme.badge_style(theme.accent);
        return (Span::styled("┃ ", style), "↕ ", style, style);
    }
    let chevron = if header.collapsed { "▸ " } else { "▾ " };
    let label_fg = if focused_selection {
        theme.text
    } else {
        theme.text_muted
    };
    let label_style =
        Style::new()
            .fg(label_fg)
            .add_modifier(if header.muted && !focused_selection {
                Modifier::DIM
            } else {
                Modifier::BOLD
            });
    (
        selection_bar(focused_selection, theme),
        chevron,
        Style::default().fg(theme.text_muted),
        label_style,
    )
}

fn collapsed_header_badge(
    header: &SidebarHeader,
    theme: &Theme,
    grabbed: bool,
) -> Option<Span<'static>> {
    if !header.collapsed {
        return None;
    }
    if header.unread_mentions > 0 {
        let style = if grabbed {
            theme.badge_style(theme.accent)
        } else {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        };
        return Some(Span::styled(format!("@{}", header.unread_mentions), style));
    }
    (header.unread_count > 0).then(|| {
        let style = if grabbed {
            theme.badge_style(theme.accent)
        } else {
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD)
        };
        Span::styled(format!("• {}", header.unread_count), style)
    })
}
