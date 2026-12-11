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
    overlays::{FilterableModalSpec, render_filterable_modal_shell},
    sidebar::truncate_to_width,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ReactionCandidate, ReactionPickerState, filtered_reactions_for_post},
    ui::render_modal_footer,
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
    let modal = render_filterable_modal_shell(
        frame,
        area,
        &FilterableModalSpec {
            size: (54, 15),
            title: &title,
            query: &picker.query,
            placeholder: &placeholder,
        },
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);

    render_results(frame, modal.results, state, picker);

    render_modal_footer(
        frame,
        modal.footer,
        &[
            ("↑/↓", &t!("help.nav")),
            ("↵", &t!("reaction_picker.toggle")),
            ("Esc", &t!("switcher.cancel")),
        ],
        state,
    );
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
    regions.reaction_list = area;
    regions.reaction_offset = start;
    state.layout.set(regions);

    let lines: Vec<Line<'static>> = entries[start..end]
        .iter()
        .enumerate()
        .map(|(offset, item)| {
            let is_selected = start + offset == selected;
            let is_active = state.has_my_reaction(picker.post_id, &item.shortcode);
            reaction_row_line(item, is_selected, is_active, &state.theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn reaction_row_line(
    item: &ReactionCandidate,
    selected: bool,
    active: bool,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let label_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let raw_code = format!(":{}:", sanitize_terminal_text(&item.shortcode));
    let trimmed = truncate_to_width(&raw_code, 20);
    let pad = 20_usize.saturating_sub(Span::raw(&trimmed).width());
    let mut spans = vec![
        Span::styled(marker.to_owned(), label_style),
        Span::styled(format!("{trimmed}{}", " ".repeat(pad)), label_style),
        Span::raw("  "),
        Span::raw(item.glyph.clone()),
    ];
    if active {
        spans.push(Span::styled(
            format!("   ({})", t!("reaction_picker.active")),
            Style::default().fg(theme.accent_secondary),
        ));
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
        let line = reaction_row_line(&item, true, false, &theme);
        let rendered: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.contains('\x07'));
        assert!(!rendered.chars().any(char::is_control));
        assert!(rendered.contains("evil"));
    }

    #[test]
    fn reaction_picker_renders_complete_right_border() -> Result<(), std::convert::Infallible> {
        let state = AppState::new(ThemePreset::Charm);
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

        assert_eq!(buf[(right_x, top_y)].symbol(), "╮");
        assert_eq!(buf[(right_x, bottom_y)].symbol(), "╯");
        for y in (top_y + 1)..bottom_y {
            assert_eq!(buf[(right_x, y)].symbol(), "│");
        }
        Ok(())
    }
}
