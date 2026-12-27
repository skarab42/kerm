//! Centered filterable emoji reaction picker modal (`r` on a selected message).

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
    sidebar::truncate_to_width,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ReactionCandidate, ReactionPickerState, filtered_reactions_for_post},
};

/// Renders the `/react` (`r`) emoji picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &ReactionPickerState,
) {
    let title = t!("reaction_picker.title");
    let placeholder = t!("reaction_picker.placeholder");
    let (nav, toggle, cancel) = (
        t!("help.nav"),
        t!("reaction_picker.toggle"),
        t!("switcher.cancel"),
    );
    let results = render_filterable_picker_chrome(
        frame,
        area,
        state,
        &FilterableModalSpec {
            size: (54, 15),
            title: &title,
            query: &picker.query,
            placeholder: &placeholder,
        },
        (&nav, &toggle, &cancel),
    );
    render_results(frame, results, state, picker);
}

fn render_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &ReactionPickerState,
) {
    let active_codes = state.my_reaction_names(picker.post_id);
    let entries = filtered_reactions_for_post(&picker.query, &active_codes, &state.custom_emojis);
    if entries.is_empty() {
        let empty = Line::from(Span::styled(
            format!("  {}", t!("reaction_picker.empty")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }

    let selected = picker.selected.min(entries.len().saturating_sub(1));
    let (start, end) = list_window(selected, entries.len(), usize::from(area.height));
    let mut regions = state.layout.get();
    regions.overlay_list = area;
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let max_width = usize::from(area.width);
    let lines: Vec<Line<'static>> = entries[start..end]
        .iter()
        .enumerate()
        .map(|(offset, item)| {
            let is_selected = start + offset == selected;
            let is_active = active_codes.iter().any(|c| c == &item.shortcode);
            reaction_row_line(item, is_selected, is_active, max_width, &state.theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn reaction_row_line(
    item: &ReactionCandidate,
    selected: bool,
    active: bool,
    max_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let label_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let raw_code = format!(":{}:", sanitize_terminal_text(&item.shortcode));
    let code_col_w = max_width.saturating_sub(6).min(20);
    let trimmed = truncate_to_width(&raw_code, code_col_w);
    let pad = code_col_w.saturating_sub(Span::raw(&trimmed).width());
    let mut used = 2 + Span::raw(&trimmed).width() + pad;
    let mut spans = vec![
        Span::styled(marker.to_owned(), label_style),
        Span::styled(format!("{trimmed}{}", " ".repeat(pad)), label_style),
    ];
    if used + 2 < max_width {
        let glyph_budget = max_width.saturating_sub(used + 2);
        let glyph = truncate_to_width(&item.glyph, glyph_budget);
        used += 2 + Span::raw(&glyph).width();
        spans.push(Span::raw("  "));
        spans.push(Span::raw(glyph));
    }
    if active && used < max_width {
        let badge = format!("   ({})", t!("reaction_picker.active"));
        let remaining = max_width.saturating_sub(used);
        if remaining >= 4 {
            spans.push(Span::styled(
                truncate_to_width(&badge, remaining),
                Style::default().fg(theme.accent_secondary),
            ));
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use kerm_tui::ThemePreset;
    use ratatui::{Terminal, backend::TestBackend};
    use uuid::Uuid;

    use super::*;

    #[test]
    fn reaction_row_line_sanitizes_control_and_osc_escapes_in_shortcode() {
        let theme = Theme::resolve(ThemePreset::Charm, false);
        let item = ReactionCandidate {
            shortcode: "\x1b]52;c;ZGF0YQ==\x07evil".to_owned(),
            glyph: "✦".to_owned(),
        };
        let line = reaction_row_line(&item, true, false, 48, &theme);
        let rendered: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.contains('\x07'));
        assert!(!rendered.chars().any(char::is_control));
        assert!(rendered.contains("evil"));
    }

    #[test]
    fn reaction_picker_renders_complete_right_border() -> Result<(), std::convert::Infallible> {
        let mut state = AppState::new(ThemePreset::Charm);
        let picker = ReactionPickerState {
            post_id: Uuid::from_u128(1),
            query: String::new(),
            selected: 0,
        };
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| {
            let area = frame.area();
            render(frame, area, &state, &picker);
        })?;

        let modal = state.layout.get().overlay_modal;
        let right_x = modal.x + modal.width - 1;
        let top_y = modal.y;
        let bottom_y = modal.y + modal.height - 1;
        let buf = terminal.backend().buffer();

        let expected_bg = state
            .theme
            .surface_elevated
            .unwrap_or_else(|| unreachable!("Charm has surface_elevated"));
        for y in top_y..=bottom_y {
            assert_eq!(buf[(modal.x, y)].symbol(), "┃");
            assert_eq!(buf[(right_x, y)].bg, expected_bg);
        }

        // Transparent / NO_COLOR fallback preserves complete rounded right border
        state.theme = Theme::monochrome();
        let mut mono_terminal = Terminal::new(TestBackend::new(80, 24))?;
        mono_terminal.draw(|frame| {
            let area = frame.area();
            render(frame, area, &state, &picker);
        })?;
        let mono_buf = mono_terminal.backend().buffer();
        assert_eq!(mono_buf[(right_x, top_y)].symbol(), "╮");
        assert_eq!(mono_buf[(right_x, bottom_y)].symbol(), "╯");
        for y in (top_y + 1)..bottom_y {
            assert_eq!(mono_buf[(right_x, y)].symbol(), "│");
        }
        Ok(())
    }
}
