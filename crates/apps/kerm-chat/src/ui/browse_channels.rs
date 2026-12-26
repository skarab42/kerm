//! Centered `/browse` channel browser modal overlay rendering.

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_chat_core::channel_lifecycle::{
    BrowseChannelFilter, BrowseChannelRow, channel_display_name,
};
use kerm_tui::{
    Theme, format_inline_text, render_horizontal_divider, render_modal_frame, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    overlays::{render_filter_input, render_two_line_modal_rows},
    render_modal_footer, spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, BrowseChannelsModalState},
};

/// Renders the `/browse` channel browser modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &BrowseChannelsModalState,
) {
    let width = area.width.saturating_sub(4).min(68);
    let height = area.height.saturating_sub(4).min(18);
    let title = t!("browse.title");
    let frame_areas = render_modal_frame(frame, area, (width, height), &title, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    regions.browse_filter_chips = [Rect::default(); 4];
    regions.browse_hide_joined_toggle = Rect::default();
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // filter input
            Constraint::Length(1), // divider
            Constraint::Length(1), // filter chips + hide joined toggle
            Constraint::Length(1), // divider
            Constraint::Min(3),    // results list
            Constraint::Length(1), // footer
        ])
        .split(frame_areas.inner);

    let placeholder = t!("browse.placeholder");
    render_filter_input(frame, chunks[0], &modal.query, &placeholder, &state.theme);
    render_horizontal_divider(frame, chunks[1], &state.theme, false);
    render_filter_bar(frame, chunks[2], state, modal);
    render_horizontal_divider(frame, chunks[3], &state.theme, false);

    let rows = state.browse_channels_rows(modal);
    render_results(frame, chunks[4], state, modal, &rows);
    render_footer(frame, chunks[5], state, modal, &rows);
}

fn filter_label(filter: BrowseChannelFilter) -> String {
    match filter {
        BrowseChannelFilter::All => t!("browse.filter_all"),
        BrowseChannelFilter::Public => t!("browse.filter_public"),
        BrowseChannelFilter::Private => t!("browse.filter_private"),
        BrowseChannelFilter::Archived => t!("browse.filter_archived"),
    }
    .into_owned()
}

fn render_filter_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &BrowseChannelsModalState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let (mut spans, chip_rects) = build_filter_chip_spans(area, modal.filter, &state.theme);
    let toggle_rect = append_hide_joined_toggle(&mut spans, area, modal.hide_joined, &state.theme);

    let mut regions = state.layout.get();
    regions.browse_filter_chips = chip_rects;
    regions.browse_hide_joined_toggle = toggle_rect;
    state.layout.set(regions);

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_filter_chip_spans(
    area: Rect,
    active: BrowseChannelFilter,
    theme: &Theme,
) -> (Vec<Span<'static>>, [Rect; 4]) {
    let active_style = theme.badge_style(theme.accent);
    let muted_style = Style::default().fg(theme.text_muted);
    let mut spans = Vec::new();
    let mut chip_rects = [Rect::default(); 4];
    let mut x = area.x;
    for (idx, &filter) in BrowseChannelFilter::ALL.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(" "));
            x = x.saturating_add(1);
        }
        let label = format!(" {} ", filter_label(filter));
        let w = u16::try_from(Span::raw(label.as_str()).width()).unwrap_or(u16::MAX);
        let clamped = w.min(area.right().saturating_sub(x));
        if clamped > 0 {
            chip_rects[idx] = Rect::new(x, area.y, clamped, 1);
        }
        let style = if filter == active {
            active_style
        } else {
            muted_style
        };
        spans.push(Span::styled(label, style));
        x = x.saturating_add(w);
    }
    (spans, chip_rects)
}

fn append_hide_joined_toggle(
    spans: &mut Vec<Span<'static>>,
    area: Rect,
    hide_joined: bool,
    theme: &Theme,
) -> Rect {
    let check = if hide_joined { "[x]" } else { "[ ]" };
    let full = format!("{check} {}", t!("browse.hide_joined"));
    let compact = format!("{check} ^H");
    let used_w: usize = spans.iter().map(Span::width).sum();
    let total_w = usize::from(area.width);
    let toggle = if used_w + 2 + Span::raw(&full).width() <= total_w {
        full
    } else if used_w + 1 + Span::raw(&compact).width() <= total_w {
        compact
    } else {
        return Rect::default();
    };
    let toggle_w = Span::raw(&toggle).width();
    let gap = total_w.saturating_sub(used_w + toggle_w);
    if gap > 0 {
        spans.push(Span::raw(" ".repeat(gap)));
    }
    let w_u16 = u16::try_from(toggle_w).unwrap_or(0);
    let style = if hide_joined {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    spans.push(Span::styled(toggle, style));
    Rect::new(area.right().saturating_sub(w_u16), area.y, w_u16, 1)
}

fn render_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &BrowseChannelsModalState,
    rows: &[BrowseChannelRow<'_>],
) {
    let muted = Style::default().fg(state.theme.text_muted);
    if modal.loading {
        let msg = format!(
            "  {} {}",
            spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame)),
            t!("browse.loading")
        );
        frame.render_widget(Paragraph::new(Line::from(Span::styled(msg, muted))), area);
        return;
    }
    if let Some(err) = modal.error.as_deref() {
        let line = Line::from(Span::styled(
            format!("  {}", sanitize_terminal_text(err)),
            Style::default().fg(state.theme.error),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }
    if rows.is_empty() {
        let msg = format!("  {}", t!("browse.empty"));
        frame.render_widget(Paragraph::new(Line::from(Span::styled(msg, muted))), area);
        return;
    }
    let theme = &state.theme;
    render_two_line_modal_rows(
        frame,
        area,
        state,
        (rows, modal.selected),
        |out, row, selected, width| {
            out.push(build_browse_line1(row, selected, width, theme));
            out.push(build_browse_line2(row.channel, selected, width, theme));
        },
    );
}

const fn channel_browse_glyph(channel: &Channel) -> &'static str {
    if channel.is_archived() {
        "⊘"
    } else if matches!(channel.kind, ChannelType::Private) {
        "🔒"
    } else {
        "#"
    }
}

fn browse_row_badge(row: &BrowseChannelRow<'_>, theme: &Theme) -> Option<(String, Style)> {
    if row.channel.is_archived() {
        Some((
            format!(" {} ", t!("browse.badge_archived")),
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC),
        ))
    } else if row.joined {
        Some((
            format!(" {} ", t!("browse.badge_joined")),
            Style::default().fg(theme.accent_secondary),
        ))
    } else {
        None
    }
}

fn build_browse_line1(
    row: &BrowseChannelRow<'_>,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let glyph = channel_browse_glyph(row.channel);
    let name = sanitize_terminal_text(channel_display_name(row.channel));
    let badge = browse_row_badge(row, theme);
    let marker = if selected { "▎ " } else { "  " };
    let badge_w = badge
        .as_ref()
        .map_or(0, |(text, _)| Span::raw(text.as_str()).width() + 1);
    let prefix_w = Span::raw(marker).width() + Span::raw(glyph).width() + 1;
    let truncated = truncate_to_width(&name, width.saturating_sub(prefix_w + badge_w));
    let line1_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    };
    let mut spans = vec![
        Span::styled(marker.to_owned(), line1_style),
        Span::styled(format!("{glyph} {truncated}"), line1_style),
    ];
    if let Some((badge_text, badge_style)) = badge {
        let used: usize = spans.iter().map(Span::width).sum();
        let gap = width.saturating_sub(used + Span::raw(badge_text.as_str()).width());
        let gap_style = if selected {
            theme.selection_style()
        } else {
            Style::default()
        };
        if gap > 0 {
            spans.push(Span::styled(" ".repeat(gap), gap_style));
        }
        spans.push(Span::styled(badge_text, badge_style));
    }
    Line::from(spans)
}

fn build_browse_line2(
    channel: &Channel,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let subtitle_raw = channel
        .purpose
        .as_deref()
        .map(format_inline_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("#{}", sanitize_terminal_text(&channel.name)));
    let subtitle = truncate_to_width(&subtitle_raw, width.saturating_sub(4));
    let style = if selected {
        theme.selection_style()
    } else {
        Style::default().fg(theme.text_muted)
    };
    Line::from(vec![
        Span::styled("    ", style),
        Span::styled(subtitle, style),
    ])
}

fn browse_primary_action_label(
    modal: &BrowseChannelsModalState,
    rows: &[BrowseChannelRow<'_>],
) -> String {
    if modal.loading || modal.error.is_some() || rows.is_empty() {
        return t!("help.open").into_owned();
    }
    let row = &rows[modal.selected.min(rows.len().saturating_sub(1))];
    if row.channel.is_archived() {
        t!("browse_channels.action_restore").into_owned()
    } else if row.joined {
        t!("help.open").into_owned()
    } else if row.channel.kind == ChannelType::Public {
        t!("browse.action_preview").into_owned()
    } else {
        t!("browse.action_private").into_owned()
    }
}

fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &BrowseChannelsModalState,
    rows: &[BrowseChannelRow<'_>],
) {
    let nav = t!("help.nav");
    let filter_hint = t!("browse.hint_filter");
    let primary = browse_primary_action_label(modal, rows);
    let close = t!("switcher.cancel");
    render_modal_footer(
        frame,
        area,
        &[
            ("↑/↓", &nav),
            ("Tab", &filter_hint),
            ("↵", &primary),
            ("Esc", &close),
        ],
        state,
    );
}
