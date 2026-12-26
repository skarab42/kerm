//! Centered `Ctrl+K` Quick Switcher modal overlay rendering.

use kerm_chat_api::models::{channel::Channel, user::User};
use kerm_chat_core::channel_lifecycle::channel_display_name;
use kerm_tui::{Theme, list_window};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    overlays::{FilterableModalSpec, render_filterable_picker_chrome},
    presence_dot,
    sidebar::{UnreadBadge, resolve_unread_badge, truncate_to_width},
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, QuickSwitcherState, SwitcherItem, channel_kind_glyph},
};

/// Renders the `Ctrl+K` Quick Switcher modal centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, sw: &QuickSwitcherState) {
    let (title, placeholder) = (t!("switcher.title"), t!("switcher.placeholder"));
    let (nav, open, cancel) = (t!("help.nav"), t!("help.open"), t!("switcher.cancel"));
    let spec = FilterableModalSpec {
        size: (58, 16),
        title: &title,
        query: &sw.query,
        placeholder: &placeholder,
    };
    let results = render_filterable_picker_chrome(
        frame,
        area,
        state,
        &spec,
        &[("↑/↓", &nav), ("↵", &open), ("Esc", &cancel)],
    );
    render_switcher_results(frame, results, state, sw);
}

fn render_switcher_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    sw: &QuickSwitcherState,
) {
    let items = state.filtered_switcher_items(&sw.query, &sw.unjoined_channels);
    if items.is_empty() {
        let text = if sw.loading_unjoined {
            format!(
                "  {} {}",
                super::spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame)),
                t!("switcher.loading")
            )
        } else {
            format!("  {}", t!("switcher.empty"))
        };
        let empty = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }

    let selected = sw.selected.min(items.len().saturating_sub(1));
    let (start, end) = list_window(selected, items.len(), usize::from(area.height));
    let mut regions = state.layout.get();
    regions.overlay_list = area;
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = items[start..end]
        .iter()
        .enumerate()
        .map(|(offset, item)| {
            let is_selected = start + offset == selected;
            match item {
                SwitcherItem::Channel(entry) => {
                    switcher_row_line(state, entry, is_selected, width, &state.theme)
                }
                SwitcherItem::UnjoinedChannel(ch) => {
                    switcher_unjoined_channel_row_line(ch, is_selected, width, &state.theme)
                }
                SwitcherItem::NewDm(user) => {
                    switcher_new_dm_row_line(state, user, is_selected, width, &state.theme)
                }
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn switcher_unjoined_channel_row_line(
    channel: &Channel,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let glyph = channel_kind_glyph(channel.kind);
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let tag = format!("  {}", t!("switcher.join_channel"));
    let reserved =
        Span::raw(marker).width() + Span::raw(glyph).width() + 1 + Span::raw(&tag).width();
    let label = truncate_to_width(
        &sanitize_terminal_text(channel_display_name(channel)),
        width.saturating_sub(reserved),
    );
    Line::from(vec![
        Span::styled(format!("{marker}{glyph} {label}"), base_style),
        Span::styled(tag, Style::default().fg(theme.accent_secondary)),
    ])
}

fn switcher_new_dm_row_line(
    state: &AppState,
    user: &User,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let (dot, dot_color) = presence_dot(state.statuses.get(&user.id), theme);
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let tag = format!("  {}", t!("switcher.new_dm"));
    let reserved = Span::raw(marker).width() + Span::raw(dot).width() + 1 + Span::raw(&tag).width();
    let raw_label = sanitize_terminal_text(user.display_label());
    let full_label = if state.is_me(user.id) {
        format!("{raw_label} {}", t!("sidebar.self_dm_suffix"))
    } else {
        raw_label
    };
    let label = truncate_to_width(&full_label, width.saturating_sub(reserved));
    Line::from(vec![
        Span::styled(marker.to_owned(), base_style),
        Span::styled(dot.to_owned(), Style::default().fg(dot_color)),
        Span::styled(format!(" {label}"), base_style),
        Span::styled(tag, Style::default().fg(theme.accent_secondary)),
    ])
}

fn switcher_row_line(
    state: &AppState,
    entry: &ChannelEntry,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let glyph = channel_kind_glyph(entry.channel.kind);
    let badge_span = resolve_unread_badge(entry).map(|badge| build_switcher_badge(badge, theme));
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else if (!entry.muted && entry.unread.has_unread) || badge_span.is_some() {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let marker = if selected { "▸ " } else { "  " };
    let reserved = Span::raw(marker).width()
        + Span::raw(glyph).width()
        + 1
        + badge_span.as_ref().map_or(0, |s| 1 + s.width());
    let label = truncate_to_width(
        &state.format_channel_label(entry),
        width.saturating_sub(reserved),
    );

    let mut spans = vec![Span::styled(format!("{marker}{glyph} {label}"), base_style)];
    if let Some(span) = badge_span {
        spans.push(Span::raw(" "));
        spans.push(span);
    }
    Line::from(spans)
}

fn build_switcher_badge(badge: UnreadBadge, theme: &Theme) -> Span<'static> {
    let (label, bg) = match badge {
        UnreadBadge::Mention(count) => (format!(" @{count} "), theme.badge_mention),
        UnreadBadge::Unread(count) => (format!(" {count} "), theme.badge_unread),
    };
    Span::styled(label, theme.badge_style(bg))
}
