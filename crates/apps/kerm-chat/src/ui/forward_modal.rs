//! Centered frameless surface-elevated Forward Post modal (`F` / `Shift+F`).

mod lower;

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::forward::{ForwardPrivacy, ForwardTarget, filtered_forward_targets};
use kerm_tui::{Theme, list_window, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use self::lower::render_lower_sections;
use super::presence_dot;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ForwardModalFocus, ForwardPostModalState, channel_kind_glyph, dm_peer_id},
};

/// Renders the centered Forward Post modal overlay.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
) {
    let title = t!("forward.title").into_owned();
    let is_private = matches!(modal.privacy, ForwardPrivacy::PrivateChannel { .. });
    let modal_w = 72.min(area.width.saturating_sub(2));
    let target_h = if is_private { 19 } else { 24 };
    let modal_h = target_h.min(area.height.saturating_sub(2));
    let frame_areas = render_modal_frame(frame, area, (modal_w, modal_h), &title, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    regions.overlay_list = Rect::default();
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    if is_private {
        let banner_h = if frame_areas.inner.height >= 14 { 2 } else { 1 };
        let [top, bottom] = split_top_and_lower(frame_areas.inner, banner_h + 1);
        render_private_header(
            frame,
            top,
            banner_h,
            &modal.source_channel_label,
            &state.theme,
        );
        render_lower_sections(frame, bottom, state, modal, true);
    } else {
        let lower_h = if frame_areas.inner.height >= 20 {
            11
        } else {
            9
        };
        let [top, bottom] = split_top_and_lower(
            frame_areas.inner,
            frame_areas.inner.height.saturating_sub(lower_h),
        );
        render_public_target_picker(frame, top, state, modal);
        render_lower_sections(frame, bottom, state, modal, false);
    }
}

fn split_top_and_lower(inner: Rect, top_h: u16) -> [Rect; 2] {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(top_h), Constraint::Min(8)])
        .split(inner);
    [chunks[0], chunks[1]]
}

fn render_private_header(
    frame: &mut Frame<'_>,
    area: Rect,
    banner_h: u16,
    source_channel_label: &str,
    theme: &Theme,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(banner_h), Constraint::Length(1)])
        .split(area);
    render_private_banner(frame, rows[0], theme);
    render_locked_destination(frame, rows[1], source_channel_label, theme);
}

fn render_public_target_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(3),
        ])
        .split(area);
    let target_focused = modal.focus == ForwardModalFocus::Target;
    render_section_label(
        frame,
        rows[0],
        &t!("forward.to_label"),
        target_focused,
        &state.theme,
    );
    let placeholder = t!("forward.search_placeholder");
    super::overlays::render_filter_input_with_focus(
        frame,
        rows[1],
        (&modal.query, &placeholder),
        target_focused,
        &state.theme,
    );
    render_target_list(frame, rows[2], state, modal);
}

fn render_section_label(
    frame: &mut Frame<'_>,
    area: Rect,
    label: &str,
    focused: bool,
    theme: &Theme,
) {
    let style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    frame.render_widget(Paragraph::new(Line::from(Span::styled(label, style))), area);
}

fn render_private_banner(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let warn_style = if theme.monochrome {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(theme.status_away)
            .add_modifier(Modifier::BOLD)
    };
    let line = Line::from(vec![
        Span::styled("⚠ ", warn_style),
        Span::styled(t!("forward.private_banner").into_owned(), warn_style),
    ]);
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: true }), area);
}

fn render_locked_destination(frame: &mut Frame<'_>, area: Rect, label: &str, theme: &Theme) {
    let prefix = format!("{} ", t!("forward.destination_label"));
    let budget = usize::from(area.width).saturating_sub(Span::raw(&prefix).width());
    let dest = truncate_to_width(&sanitize_terminal_text(label), budget);
    let line = Line::from(vec![
        Span::styled(prefix, Style::default().fg(theme.text_muted)),
        Span::styled(
            dest,
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_target_list(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
) {
    let me_id = state.me.as_ref().map(|m| m.id);
    let targets = filtered_forward_targets(
        &modal.privacy,
        &state.channel_entries,
        &state.users,
        me_id,
        &modal.query,
    );
    if targets.is_empty() {
        let empty = Line::from(Span::styled(
            format!("  {}", t!("forward.no_matches")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }

    let selected = modal.selected.min(targets.len().saturating_sub(1));
    let (start, end) = list_window(selected, targets.len(), usize::from(area.height));
    let mut regions = state.layout.get();
    regions.overlay_list = area;
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let width = usize::from(area.width);
    let list_focused = modal.focus == ForwardModalFocus::Target;
    let lines: Vec<Line<'static>> = targets[start..end]
        .iter()
        .enumerate()
        .map(|(offset, target)| {
            let is_selected = start + offset == selected;
            render_target_row(state, *target, is_selected, list_focused, width)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_target_row(
    state: &AppState,
    target: ForwardTarget<'_>,
    selected: bool,
    focused: bool,
    width: usize,
) -> Line<'static> {
    let theme = &state.theme;
    let marker = if selected { "▸ " } else { "  " };
    let text_style = if selected && focused {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    match target {
        ForwardTarget::ExistingChannel(entry) => {
            let (glyph, glyph_style) = if entry.channel.kind == ChannelType::Direct {
                let peer = dm_peer_id(&entry.channel.name, state.me.as_ref().map(|m| m.id));
                let (dot, color) = presence_dot(peer.and_then(|id| state.statuses.get(&id)), theme);
                (dot, Style::default().fg(color))
            } else {
                (channel_kind_glyph(entry.channel.kind), text_style)
            };
            let reserved = Span::raw(marker).width() + Span::raw(glyph).width() + 1;
            let label = truncate_to_width(
                &sanitize_terminal_text(&state.format_channel_label(entry)),
                width.saturating_sub(reserved),
            );
            Line::from(vec![
                Span::styled(marker.to_owned(), text_style),
                Span::styled(glyph.to_owned(), glyph_style),
                Span::styled(format!(" {label}"), text_style),
            ])
        }
        ForwardTarget::NewDm(user) => {
            let (dot, dot_color) = presence_dot(state.statuses.get(&user.id), theme);
            let tag = format!("  {}", t!("switcher.new_dm"));
            let reserved =
                Span::raw(marker).width() + Span::raw(dot).width() + 1 + Span::raw(&tag).width();
            let label = truncate_to_width(
                &sanitize_terminal_text(user.display_label()),
                width.saturating_sub(reserved),
            );
            Line::from(vec![
                Span::styled(marker.to_owned(), text_style),
                Span::styled(dot.to_owned(), Style::default().fg(dot_color)),
                Span::styled(format!(" {label}"), text_style),
                Span::styled(tag, Style::default().fg(theme.accent_secondary)),
            ])
        }
    }
}
