//! Channel and DM sidebar list item builder.

use kerm_chat_api::models::channel::ChannelType;
use kerm_tui::Theme;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
};

use super::{build_sidebar_badge, selection_bar};
use crate::{
    state::{AppState, ChannelEntry, MainView, channel_kind_glyph},
    ui::sidebar::{resolve_unread_badge, truncate_to_width},
};

/// Builds a rendered Ratatui [`ListItem`] for a channel or DM row.
pub(super) fn build_channel_item<'a>(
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
    let label = truncate_to_width(&state.format_channel_label(entry), max_label_w);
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
