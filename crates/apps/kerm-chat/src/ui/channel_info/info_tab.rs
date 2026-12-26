//! `Info` tab renderer for the Channel Info & Members modal.

use kerm_chat_core::sidebar::is_channel_favorited;
use kerm_tui::{Theme, format_inline_text, render_horizontal_divider, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelInfoModalState, ChannelInfoQuickAction},
    ui::spinner_glyph,
};

/// Renders the `Info` tab body (topic, purpose, stats, and selectable quick actions).
pub(super) fn render_info_tab(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let quick_actions =
        ChannelInfoQuickAction::available(state.is_unjoined_preview_channel(modal.channel_id));
    let actions_height = u16::try_from(quick_actions.len() + 2).unwrap_or(6);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(actions_height),
        ])
        .split(area);

    render_metadata(frame, chunks[0], state, modal);
    render_horizontal_divider(frame, chunks[1], &state.theme, false);
    render_quick_actions(frame, chunks[2], state, modal);
}

fn render_metadata(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    let channel = state.channel_or_preview(modal.channel_id);
    let topic = cleaned_field(channel.and_then(|ch| ch.header.as_deref()));
    let purpose = cleaned_field(channel.and_then(|ch| ch.purpose.as_deref()));
    let mut lines = Vec::new();
    push_field_section(
        &mut lines,
        &t!("channel_info.topic_heading"),
        topic.as_deref(),
        &t!("channel_info.topic_empty"),
        &state.theme,
    );
    lines.push(Line::raw(""));
    push_field_section(
        &mut lines,
        &t!("channel_info.purpose_heading"),
        purpose.as_deref(),
        &t!("channel_info.purpose_empty"),
        &state.theme,
    );
    lines.push(Line::raw(""));
    lines.push(build_stats_line(state, modal, &state.theme));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn cleaned_field(raw: Option<&str>) -> Option<String> {
    raw.map(format_inline_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn push_field_section(
    lines: &mut Vec<Line<'static>>,
    heading: &str,
    value: Option<&str>,
    empty_fallback: &str,
    theme: &Theme,
) {
    lines.push(Line::from(Span::styled(
        heading.to_owned(),
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    )));
    let (body, style) = value.map_or_else(
        || {
            (
                format!("  {empty_fallback}"),
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::ITALIC),
            )
        },
        |text| {
            (
                format!("  {}", sanitize_terminal_text(text)),
                Style::default().fg(theme.text),
            )
        },
    );
    lines.push(Line::from(Span::styled(body, style)));
}

fn build_stats_line(
    state: &AppState,
    modal: &ChannelInfoModalState,
    theme: &Theme,
) -> Line<'static> {
    if let Some(err) = modal.error.as_deref()
        && modal.snapshot.is_none()
    {
        return Line::from(Span::styled(
            format!("  {}", sanitize_terminal_text(err)),
            Style::default().fg(theme.error),
        ));
    }
    let Some(snapshot) = &modal.snapshot else {
        let msg = format!(
            "  {} {}",
            spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame)),
            t!("channel_info.loading")
        );
        return Line::from(Span::styled(msg, Style::default().fg(theme.text_muted)));
    };
    let counts = &snapshot.stats;
    let mut parts =
        vec![t!("channel_info.stats_members", count = counts.member_count).into_owned()];
    if counts.guest_count > 0 {
        parts.push(t!("channel_info.stats_guests", count = counts.guest_count).into_owned());
    }
    parts.push(t!("channel_info.stats_pinned", count = counts.pinnedpost_count).into_owned());
    parts.push(t!("channel_info.stats_files", count = counts.files_count).into_owned());
    Line::from(Span::styled(
        format!("  {}", parts.join(" · ")),
        Style::default().fg(theme.text_muted),
    ))
}

fn render_quick_actions(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let theme = &state.theme;
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("channel_info.quick_actions_heading").into_owned(),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ))),
        Rect::new(area.x, area.y, area.width, 1),
    );

    let quick_actions =
        ChannelInfoQuickAction::available(state.is_unjoined_preview_channel(modal.channel_id));
    let list_y = area.y.saturating_add(1);
    let list_h = area
        .bottom()
        .saturating_sub(list_y)
        .min(u16::try_from(quick_actions.len()).unwrap_or(4));
    if list_h == 0 {
        return;
    }
    let list_area = Rect::new(area.x, list_y, area.width, list_h);
    let mut regions = state.layout.get();
    regions.overlay_list = list_area;
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    let favorited = is_channel_favorited(modal.channel_id, &state.categories);
    let muted = state
        .channel_entries
        .iter()
        .find(|entry| entry.channel.id == modal.channel_id)
        .is_some_and(|entry| entry.muted);
    let width = usize::from(list_area.width);
    let selected = modal
        .info_selected
        .min(quick_actions.len().saturating_sub(1));

    let lines: Vec<Line<'static>> = quick_actions
        .iter()
        .enumerate()
        .take(usize::from(list_h))
        .map(|(idx, &action)| {
            build_quick_action_line(action, idx == selected, (favorited, muted), width, theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), list_area);
}

fn build_quick_action_line(
    action: ChannelInfoQuickAction,
    selected: bool,
    (favorited, muted): (bool, bool),
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let (label, status) = quick_action_copy(action, favorited, muted);
    let marker_w = Span::raw(marker).width();
    let status_w = Span::raw(&status).width();
    let truncated_label = truncate_to_width(&label, width.saturating_sub(marker_w + status_w + 2));
    let label_w = Span::raw(&truncated_label).width();

    let (text_style, status_style) = if selected {
        (
            theme.selection_style().add_modifier(Modifier::BOLD),
            theme.selection_style(),
        )
    } else {
        (
            Style::default().fg(theme.text),
            Style::default().fg(theme.text_muted),
        )
    };
    let gap = width.saturating_sub(marker_w + label_w + status_w).max(1);
    Line::from(vec![
        Span::styled(marker.to_owned(), text_style),
        Span::styled(truncated_label, text_style),
        Span::styled(" ".repeat(gap), status_style),
        Span::styled(status, status_style),
    ])
}

fn quick_action_copy(
    action: ChannelInfoQuickAction,
    favorited: bool,
    muted: bool,
) -> (String, String) {
    let (label_key, status_key) = match action {
        ChannelInfoQuickAction::Favorite => (
            "channel_info.action_favorite",
            if favorited {
                "channel_info.state_on"
            } else {
                "channel_info.state_off"
            },
        ),
        ChannelInfoQuickAction::Mute => (
            "channel_info.action_mute",
            if muted {
                "channel_info.state_muted"
            } else {
                "channel_info.state_unmuted"
            },
        ),
        ChannelInfoQuickAction::Notifications => (
            "channel_info.action_notifications",
            "channel_info.action_notifications_hint",
        ),
        ChannelInfoQuickAction::CopyLink => (
            "channel_info.action_copy_link",
            "channel_info.action_copy_link_hint",
        ),
    };
    (t!(label_key).into_owned(), t!(status_key).into_owned())
}
