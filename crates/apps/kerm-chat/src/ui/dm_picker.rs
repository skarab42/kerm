//! Centered filterable Direct & Group Message picker modal (`/msg`).

mod rows;

use kerm_chat_core::model::MAX_GM_PEERS;
use kerm_tui::{Theme, list_window, render_horizontal_divider, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;
use uuid::Uuid;

use self::rows::{group_row_line, user_row_line};
use super::{
    overlays::render_filter_input, render_modal_footer, sidebar::truncate_to_width, spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, DmPickerItem, DmPickerState},
};

/// Renders the `/msg` Direct / Group Message picker modal centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, picker: &DmPickerState) {
    let title = modal_title(picker);
    let modal = render_modal_frame(frame, area, (62, 20), &title, &state.theme);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);

    let has_chips = !picker.selected_peers.is_empty();
    let has_notice = picker.limit_notice.is_some();
    let mut constraints = Vec::with_capacity(6);
    if has_chips {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Length(1)); // filter input
    constraints.push(Constraint::Length(1)); // divider
    constraints.push(Constraint::Min(3)); // results list
    if has_notice {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Length(1)); // footer hints
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(modal.inner);

    let mut idx = 0;
    if has_chips {
        render_selected_chips(frame, chunks[idx], state, picker);
        idx += 1;
    }
    render_filter_input(
        frame,
        chunks[idx],
        &picker.query,
        &t!("dm_picker.placeholder"),
        &state.theme,
    );
    render_horizontal_divider(frame, chunks[idx + 1], &state.theme, false);
    let results_area = chunks[idx + 2];
    idx += 3;
    if let Some(notice) = &picker.limit_notice {
        render_limit_notice(frame, chunks[idx], notice, &state.theme);
        idx += 1;
    }
    render_picker_footer(frame, chunks[idx], state, picker.selected_peers.len());
    render_results_area(frame, results_area, state, picker);
}

fn modal_title(picker: &DmPickerState) -> String {
    if picker.selected_peers.is_empty() {
        t!("dm_picker.title").into_owned()
    } else {
        t!(
            "dm_picker.title_count",
            count = picker.selected_peers.len(),
            max = MAX_GM_PEERS
        )
        .into_owned()
    }
}

fn render_selected_chips(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &DmPickerState,
) {
    let max_width = usize::from(area.width);
    if max_width == 0 {
        return;
    }
    let chip_style = Style::default()
        .fg(state.theme.accent)
        .add_modifier(Modifier::BOLD);
    let sep_style = Style::default().fg(state.theme.text_muted);
    let spans = build_chip_spans(state, picker, max_width, chip_style, sep_style);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_chip_spans(
    state: &AppState,
    picker: &DmPickerState,
    max_width: usize,
    chip_style: Style,
    sep_style: Style,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut used = 0usize;
    let total = picker.selected_peers.len();
    for (i, &peer_id) in picker.selected_peers.iter().enumerate() {
        let label = format!("[× {}]", resolve_peer_chip_name(state, picker, peer_id));
        let chip_w = Span::raw(&label).width();
        let rem_after = total - i - 1;
        let overflow_w = if rem_after > 0 {
            Span::raw(format!(" +{rem_after}")).width()
        } else {
            0
        };
        if used + usize::from(i > 0) + chip_w + overflow_w > max_width {
            if i == 0 {
                let clipped = truncate_to_width(&label, max_width.saturating_sub(overflow_w));
                spans.push(Span::styled(clipped, chip_style));
            }
            let hidden = if i == 0 { rem_after } else { total - i };
            if hidden > 0 {
                spans.push(Span::styled(format!(" +{hidden}"), sep_style));
            }
            break;
        }
        if i > 0 {
            spans.push(Span::raw(" "));
            used += 1;
        }
        spans.push(Span::styled(label, chip_style));
        used += chip_w;
    }
    spans
}

fn resolve_peer_chip_name(state: &AppState, picker: &DmPickerState, peer_id: Uuid) -> String {
    if let Some(user) = state
        .users
        .get(&peer_id)
        .or_else(|| picker.results.iter().find(|u| u.id == peer_id))
    {
        return sanitize_terminal_text(&user.username);
    }
    peer_id.to_string().chars().take(8).collect()
}

fn render_limit_notice(frame: &mut Frame<'_>, area: Rect, notice: &str, theme: &Theme) {
    let text = truncate_to_width(
        &format!(" {}", sanitize_terminal_text(notice)),
        usize::from(area.width),
    );
    let line = Line::from(Span::styled(text, Style::default().fg(theme.error)));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_picker_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    selected_count: usize,
) {
    let nav = t!("dm_picker.nav");
    let close = t!("help_modal.close");
    let (tab_hint, enter_hint) = match selected_count {
        0 => (t!("dm_picker.select"), t!("dm_picker.open_item")),
        1 => (t!("dm_picker.toggle"), t!("dm_picker.open")),
        n => (
            t!("dm_picker.toggle"),
            t!("dm_picker.create_gm", count = n + 1),
        ),
    };
    render_modal_footer(
        frame,
        area,
        &[
            ("↑/↓", &nav),
            ("Tab", &tab_hint),
            ("↵", &enter_hint),
            ("Esc", &close),
        ],
        state,
    );
}

fn render_results_area(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &DmPickerState,
) {
    let items = state.dm_picker_items(picker);
    if items.is_empty() {
        let text = if picker.loading || picker.group_loading {
            format!(
                "  {} {}",
                spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame)),
                t!("dm_picker.loading")
            )
        } else {
            format!("  {}", t!("dm_picker.empty"))
        };
        let line = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    let selected = picker.selected.min(items.len().saturating_sub(1));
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
            match *item {
                DmPickerItem::User(candidate) => {
                    user_row_line(state, picker, candidate, is_selected, width)
                }
                DmPickerItem::GroupMessage(channel) => {
                    group_row_line(channel, is_selected, width, &state.theme)
                }
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}
