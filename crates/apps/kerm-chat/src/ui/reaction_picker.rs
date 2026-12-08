//! Centered Charm-styled filterable emoji reaction picker modal (`r` on a selected message).

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};
use rust_i18n::t;

use super::{overlays::centered_rect, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ReactionPickerState},
    ui::render_modal_footer,
};

/// Default quick-access reaction shortcodes shown when the filter input is empty.
const QUICK_REACTIONS: &[&str] = &[
    "+1",
    "heart",
    "joy",
    "tada",
    "eyes",
    "rocket",
    "fire",
    "100",
    "pray",
    "white_check_mark",
];

/// Maximum number of emoji search results returned for a filter query.
const MAX_REACTION_RESULTS: usize = 24;

/// A single candidate row in the reaction picker (`shortcode` + rendered `glyph`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionCandidate {
    pub(crate) shortcode: String,
    pub(crate) glyph: String,
}

/// Built-in Infomaniak kChat system emoji shortcodes.
const KCHAT_SYSTEM_EMOJIS: &[&str] = &[
    "kchat",
    "kmeet",
    "calendar",
    "chk",
    "contacts",
    "kdrive",
    "ksuite",
    "mail",
    "kpaste",
    "swisstransfer",
    "tasks",
];

/// Returns quick-reaction presets (when `query` is empty, with `active_codes` promoted first)
/// or ranked standard + custom workspace emoji matches.
#[must_use]
pub(crate) fn filtered_reactions_for_post(
    query: &str,
    active_codes: &[String],
    custom_emojis: &[kerm_chat_api::models::emoji::CustomEmoji],
) -> Vec<ReactionCandidate> {
    let needle = query.trim().trim_matches(':').to_lowercase();
    if needle.is_empty() {
        return quick_reaction_candidates(active_codes);
    }

    let mut ranked: Vec<(u8, String, String)> = Vec::new();
    for emoji in emojis::iter() {
        if let Some((rank, code)) = match_emoji(emoji, &needle) {
            ranked.push((
                rank,
                code.to_owned(),
                sanitize_terminal_text(emoji.as_str()),
            ));
        }
    }
    append_custom_emoji_matches(&mut ranked, &needle, custom_emojis);
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(MAX_REACTION_RESULTS)
        .map(|(_, shortcode, glyph)| ReactionCandidate { shortcode, glyph })
        .collect()
}

fn append_custom_emoji_matches(
    ranked: &mut Vec<(u8, String, String)>,
    needle: &str,
    custom_emojis: &[kerm_chat_api::models::emoji::CustomEmoji],
) {
    let names = custom_emojis
        .iter()
        .map(|e| e.name.as_str())
        .chain(KCHAT_SYSTEM_EMOJIS.iter().copied());
    for name in names {
        let lower = name.to_lowercase();
        let rank = if lower == needle {
            Some(0)
        } else if lower.starts_with(needle) {
            Some(1)
        } else if lower.contains(needle) {
            Some(2)
        } else {
            None
        };
        if let Some(r) = rank
            && !ranked.iter().any(|(_, existing, _)| existing == name)
        {
            ranked.push((r, name.to_owned(), "✦".to_owned()));
        }
    }
}

fn quick_reaction_candidates(active_codes: &[String]) -> Vec<ReactionCandidate> {
    let mut out = Vec::new();
    for code in active_codes {
        let glyph = emojis::get_by_shortcode(code).map_or_else(
            || format!(":{}:", sanitize_terminal_text(code)),
            |e| sanitize_terminal_text(e.as_str()),
        );
        out.push(ReactionCandidate {
            shortcode: code.clone(),
            glyph,
        });
    }
    for &code in QUICK_REACTIONS {
        if out.iter().any(|c| c.shortcode == code) {
            continue;
        }
        if let Some(e) = emojis::get_by_shortcode(code) {
            out.push(ReactionCandidate {
                shortcode: code.to_owned(),
                glyph: sanitize_terminal_text(e.as_str()),
            });
        }
    }
    out
}

fn match_emoji<'a>(emoji: &'a emojis::Emoji, needle: &str) -> Option<(u8, &'a str)> {
    let primary = emoji.shortcode()?;
    let mut best: Option<(u8, &'a str)> = None;
    for code in emoji.shortcodes() {
        let rank = if code == needle {
            Some(0)
        } else if code.starts_with(needle) {
            Some(1)
        } else if code.contains(needle) {
            Some(2)
        } else {
            None
        };
        if let Some(r) = rank
            && best.is_none_or(|(prev, _)| r < prev)
        {
            best = Some((r, code));
        }
    }
    if best.is_some() {
        return best;
    }
    emoji
        .name()
        .to_lowercase()
        .contains(needle)
        .then_some((3, primary))
}

/// Renders the `/react` (`r`) emoji picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &ReactionPickerState,
) {
    let modal = centered_rect(area, 54, 15);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("reaction_picker.title"));
    let block = Block::default()
        .borders(Borders::TOP | Borders::BOTTOM | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(state.theme.border_style(true))
        .padding(Padding::new(1, 1, 0, 0))
        .title(Span::styled(title, state.theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // filter input
            Constraint::Length(1), // divider
            Constraint::Min(3),    // emoji list
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    render_filter_input(frame, chunks[0], &picker.query, &state.theme);
    let rule = "─".repeat(usize::from(chunks[1].width));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            rule,
            Style::default().fg(state.theme.divider),
        ))),
        chunks[1],
    );
    render_results(frame, chunks[2], state, picker);

    render_modal_footer(
        frame,
        chunks[3],
        &[
            ("↑/↓", &t!("help.nav")),
            ("↵", &t!("reaction_picker.toggle")),
            ("Esc", &t!("switcher.cancel")),
        ],
        state,
    );
}

fn render_filter_input(frame: &mut Frame<'_>, area: Rect, query: &str, theme: &Theme) {
    let prompt = Span::styled(
        "❯ ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    let line = if query.is_empty() {
        Line::from(vec![
            prompt,
            Span::styled(
                t!("reaction_picker.placeholder").into_owned(),
                Style::default().fg(theme.text_muted),
            ),
        ])
    } else {
        Line::from(vec![
            prompt,
            Span::styled(
                sanitize_terminal_text(query),
                Style::default().fg(theme.text),
            ),
            Span::styled("█", Style::default().fg(theme.accent)),
        ])
    };
    frame.render_widget(Paragraph::new(line), area);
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

    let visible = usize::from(area.height).max(1);
    let selected = picker.selected.min(entries.len().saturating_sub(1));
    let start = selected.saturating_add(1).saturating_sub(visible);
    let mut regions = state.layout.get();
    regions.reaction_list = area;
    regions.reaction_offset = start;
    state.layout.set(regions);

    let end = (start + visible).min(entries.len());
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
}
