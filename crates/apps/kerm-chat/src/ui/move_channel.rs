//! Centered `Move to…` sidebar category picker modal (`M`).

use kerm_chat_core::sidebar::MoveTarget;
use kerm_tui::{Theme, list_window, modal_cancel_key, modal_confirm_key, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    action::category_manage::move_target_label,
    format::sanitize_terminal_text,
    state::{AppState, MoveChannelModalState},
    ui::render_modal_footer,
};

const MODAL_WIDTH: u16 = 52;

/// Shared layout spec for a centered simple list picker modal (`Move to…`, `Sort category`).
pub(super) struct SimplePickerModalSpec<'a> {
    pub width: u16,
    pub height: u16,
    pub title: &'a str,
    pub selected: usize,
    pub len: usize,
    pub confirm_label: &'a str,
}

/// Renders a centered frameless surface-elevated simple list picker modal with windowed rows and confirm/cancel footer.
pub(super) fn render_simple_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &SimplePickerModalSpec<'_>,
    build_lines: impl FnOnce(std::ops::Range<usize>, usize) -> Vec<Line<'static>>,
) {
    let frame_areas = render_modal_frame(
        frame,
        area,
        (spec.width, spec.height),
        spec.title,
        &state.theme,
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(frame_areas.inner);
    let (start, end) = list_window(spec.selected, spec.len, usize::from(chunks[0].height));
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: frame_areas.outer,
        overlay_list: chunks[0],
        overlay_list_offset: start,
        ..state.layout.get()
    });
    let lines = build_lines(start..end, usize::from(chunks[0].width));
    frame.render_widget(Paragraph::new(lines), chunks[0]);
    let cancel_label = t!("switcher.cancel");
    let mut owned_bindings: Vec<(String, &str)> = Vec::with_capacity(2);
    if let Some(confirm) = modal_confirm_key(&state.keymap.common) {
        owned_bindings.push((confirm, spec.confirm_label));
    }
    if let Some(cancel) = modal_cancel_key(&state.keymap.common) {
        owned_bindings.push((cancel, cancel_label.as_ref()));
    }
    let bindings: Vec<(&str, &str)> = owned_bindings
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .collect();
    render_modal_footer(frame, chunks[2], &bindings, state);
}

/// Renders a centered frameless surface-elevated simple list picker modal over `items` with a per-item row builder.
pub(super) fn render_simple_picker_items<T>(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (spec, items): (&SimplePickerModalSpec<'_>, &[T]),
    render_item: impl Fn(&T, bool, usize) -> Line<'static>,
) {
    render_simple_picker_modal(frame, area, state, spec, |window, width| {
        items[window.clone()]
            .iter()
            .enumerate()
            .map(|(rel_idx, item)| {
                render_item(item, window.start + rel_idx == spec.selected, width)
            })
            .collect()
    });
}

/// Renders the `Move to…` category picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &MoveChannelModalState,
) {
    let rows = modal.targets.len().clamp(1, 10);
    let title = modal_title(&modal.channel_label, area.width);
    let confirm = t!("move_channel.confirm");
    let spec = SimplePickerModalSpec {
        width: MODAL_WIDTH,
        height: u16::try_from(rows.saturating_add(6)).unwrap_or(10),
        title: &title,
        selected: modal.selected,
        len: modal.targets.len(),
        confirm_label: &confirm,
    };
    render_simple_picker_items(
        frame,
        area,
        state,
        (&spec, &modal.targets),
        |target, selected, width| target_row_line(target, selected, width, &state.theme),
    );
}

/// Truncates a modal title to fit within `modal_width.min(area_width)` minus border/padding.
pub(super) fn truncated_modal_title(raw_title: &str, modal_width: u16, area_width: u16) -> String {
    let budget = usize::from(modal_width.min(area_width)).saturating_sub(6);
    truncate_to_width(raw_title, budget)
}

fn modal_title(channel_label: &str, area_width: u16) -> String {
    let channel_name = sanitize_terminal_text(channel_label);
    let raw_title = t!("move_channel.title", channel = channel_name.as_str());
    truncated_modal_title(&raw_title, MODAL_WIDTH, area_width)
}

fn target_row_line(
    target: &MoveTarget,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let glyph = match target.kind.as_str() {
        "favorites" => "★ ",
        "channels" => "# ",
        "direct_messages" => "@ ",
        _ => "▪ ",
    };
    let current_suffix = if target.is_current {
        format!("  ● ({})", t!("theme_picker.current"))
    } else {
        String::new()
    };
    let reserved =
        Span::raw(marker).width() + Span::raw(glyph).width() + Span::raw(&current_suffix).width();
    let label = truncate_to_width(&move_target_label(target), width.saturating_sub(reserved));

    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let glyph_style = if selected {
        text_style
    } else if target.kind == "favorites" {
        Style::default().fg(theme.accent_secondary)
    } else {
        Style::default().fg(theme.text_muted)
    };

    let mut spans = vec![
        Span::styled(marker, text_style),
        Span::styled(glyph, glyph_style),
        Span::styled(label, text_style),
    ];
    if !current_suffix.is_empty() {
        spans.push(Span::styled(
            current_suffix,
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}
