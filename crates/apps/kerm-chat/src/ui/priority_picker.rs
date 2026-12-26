//! Centered Composer Message Priority picker modal (`Alt+m` / `/priority`) and composer
//! priority indicator chip.

use kerm_chat_api::models::post::PostPriorityLevel;
use kerm_chat_core::messages::ComposerPriority;
use kerm_tui::{Theme, render_horizontal_divider, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{message_item::build_priority_badge, render_modal_footer};
use crate::{
    keymap::ChatComposerAction,
    state::{AppState, PriorityPickerState},
};

const MODAL_WIDTH: u16 = 54;
const MODAL_HEIGHT: u16 = 14;

/// Renders [`crate::state::Overlay::PriorityPicker`] centered over `area` and records hit-testing
/// regions for mouse interaction.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: PriorityPickerState,
) {
    let title = t!("priority.modal_title").into_owned();
    let shell = render_modal_frame(
        frame,
        area,
        (MODAL_WIDTH, MODAL_HEIGHT),
        &title,
        &state.theme,
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5), // 3 radio rows + 2 checkbox rows
            Constraint::Length(1), // breathing space
            Constraint::Length(2), // contextual helper hint
            Constraint::Length(1), // divider
            Constraint::Length(1), // footer key hints
        ])
        .split(shell.inner);

    render_rows(frame, chunks[0], modal, &state.theme);
    render_hint(frame, chunks[2], modal, &state.theme);
    render_horizontal_divider(frame, chunks[3], &state.theme, false);

    let nav = t!("help.nav").into_owned();
    let select = t!("priority.footer_select").into_owned();
    let apply = t!("priority.footer_apply").into_owned();
    let cancel = t!("priority.footer_cancel").into_owned();
    let footer = [
        ("↑↓", nav.as_str()),
        ("Space", select.as_str()),
        ("↵", apply.as_str()),
        ("Esc", cancel.as_str()),
    ];

    super::overlays::record_modal_list_regions(state, shell.outer, chunks[0]);
    render_modal_footer(frame, chunks[4], &footer, state);
}

fn render_rows(frame: &mut Frame<'_>, area: Rect, modal: PriorityPickerState, theme: &Theme) {
    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = (0..PriorityPickerState::ROW_COUNT)
        .map(|row| build_row(modal, row, width, theme))
        .collect();
    frame.render_widget(ratatui::widgets::Paragraph::new(lines), area);
}

fn build_row(modal: PriorityPickerState, row: usize, width: usize, theme: &Theme) -> Line<'static> {
    let selected = row == modal.selected;
    let enabled = modal.is_row_enabled(row);
    let (indicator, label, pill) = row_content(modal.draft, row, theme);

    let marker = if selected { "▸ " } else { "  " };
    let marker_style = if selected {
        Style::default().fg(theme.accent)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let indicator_style = if !enabled {
        Style::default().fg(theme.text_muted)
    } else if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.accent_secondary)
    };
    let label_style = if !enabled {
        Style::default().fg(theme.text_muted)
    } else if selected {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let pill_w = pill.as_ref().map_or(0, |span| span.width() + 2);
    let prefix_w = 2 + Span::raw(indicator).width() + 1;
    let label_budget = width.saturating_sub(prefix_w + pill_w).max(6);
    let trimmed_label = truncate_to_width(&label, label_budget);

    let mut spans = vec![
        Span::styled(marker, marker_style),
        Span::styled(indicator, indicator_style),
        Span::raw(" "),
        Span::styled(trimmed_label, label_style),
    ];
    if let Some(pill_span) = pill {
        spans.push(Span::raw("  "));
        spans.push(pill_span);
    }
    Line::from(spans)
}

const fn radio_glyph(active: bool) -> &'static str {
    if active { "(●)" } else { "( )" }
}

const fn check_glyph(checked: bool) -> &'static str {
    if checked { "[x]" } else { "[ ]" }
}

fn row_content(
    draft: ComposerPriority,
    row: usize,
    theme: &Theme,
) -> (&'static str, String, Option<Span<'static>>) {
    match row {
        PriorityPickerState::ROW_STANDARD => (
            radio_glyph(draft.level == PostPriorityLevel::Standard),
            t!("priority.level_standard").into_owned(),
            None,
        ),
        PriorityPickerState::ROW_IMPORTANT => (
            radio_glyph(draft.level == PostPriorityLevel::Important),
            t!("priority.level_important").into_owned(),
            build_priority_badge(PostPriorityLevel::Important, theme),
        ),
        PriorityPickerState::ROW_URGENT => (
            radio_glyph(draft.level == PostPriorityLevel::Urgent),
            t!("priority.level_urgent").into_owned(),
            build_priority_badge(PostPriorityLevel::Urgent, theme),
        ),
        PriorityPickerState::ROW_ACK => (
            check_glyph(draft.requested_ack),
            t!("priority.opt_request_ack").into_owned(),
            None,
        ),
        PriorityPickerState::ROW_PERSISTENT => (
            check_glyph(draft.persistent_notifications),
            t!("priority.opt_persistent_notifications").into_owned(),
            None,
        ),
        _ => ("   ", String::new(), None),
    }
}

fn render_hint(frame: &mut Frame<'_>, area: Rect, modal: PriorityPickerState, theme: &Theme) {
    let key = match modal.selected {
        PriorityPickerState::ROW_STANDARD => "priority.hint_standard",
        PriorityPickerState::ROW_IMPORTANT => "priority.hint_important",
        PriorityPickerState::ROW_URGENT => "priority.hint_urgent",
        PriorityPickerState::ROW_ACK if modal.is_row_enabled(PriorityPickerState::ROW_ACK) => {
            "priority.hint_ack"
        }
        PriorityPickerState::ROW_ACK => "priority.hint_ack_disabled",
        PriorityPickerState::ROW_PERSISTENT
            if modal.is_row_enabled(PriorityPickerState::ROW_PERSISTENT) =>
        {
            "priority.hint_persistent"
        }
        _ => "priority.hint_persistent_disabled",
    };
    let line = Line::from(Span::styled(
        t!(key).into_owned(),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(
        ratatui::widgets::Paragraph::new(line).wrap(ratatui::widgets::Wrap { trim: true }),
        area,
    );
}

/// Builds a compact priority badge prefix (pill + optional `✓` / `🔔` icons) for the attachments
/// summary line when both pending attachments and a non-standard composer priority are active.
pub(super) fn composer_priority_prefix_spans(
    priority: ComposerPriority,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let Some(pill) = build_priority_badge(priority.level, theme) else {
        return Vec::new();
    };
    let mut spans = vec![Span::raw("  "), pill];
    let mut markers = String::new();
    if priority.requested_ack {
        markers.push_str(" ✓");
    }
    if priority.persistent_notifications {
        markers.push_str(" 🔔");
    }
    if !markers.is_empty() {
        spans.push(Span::styled(
            markers,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    spans
}

/// Renders the standalone composer priority indicator chip in the transient slot above the composer.
pub(super) fn render_composer_priority_line(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let priority = state.composer_priority;
    let theme = &state.theme;
    let Some(pill) = build_priority_badge(priority.level, theme) else {
        return;
    };
    let key_label = state
        .keymap
        .composer
        .primary_key(ChatComposerAction::MessagePriority)
        .unwrap_or_else(|| "Alt+m".to_owned());
    let hint = format!("[{key_label}]");

    let mut flags = Vec::new();
    if priority.requested_ack {
        flags.push(format!("✓ {}", t!("priority.chip_ack")));
    }
    if priority.persistent_notifications {
        flags.push(format!("🔔 {}", t!("priority.chip_persistent")));
    }
    let flags_text = flags.join("  ");

    let width = usize::from(area.width);
    let pill_w = pill.width();
    let hint_w = Span::raw(&hint).width();
    let mut spans = vec![Span::raw("  "), pill];
    let mut used = 2 + pill_w;

    if !flags_text.is_empty() {
        let budget = width.saturating_sub(used + hint_w + 4);
        if budget > 0 {
            let trimmed = truncate_to_width(&flags_text, budget);
            used += 2 + Span::raw(&trimmed).width();
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                trimmed,
                Style::default().fg(theme.accent_secondary),
            ));
        }
    }

    if used + 2 + hint_w <= width {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(hint, Style::default().fg(theme.text_muted)));
    }
    frame.render_widget(ratatui::widgets::Paragraph::new(Line::from(spans)), area);
}
