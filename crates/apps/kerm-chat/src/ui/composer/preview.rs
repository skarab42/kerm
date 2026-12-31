//! Docked live Markdown preview rendered directly above the active main or thread composer.

use kerm_tui::{MarkdownOptions, Theme, render_markdown_with_links, wrap_linked_spans_detailed};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    format::prepare_chat_markdown, keymap::ChatComposerAction, state::AppState,
    ui::sidebar::truncate_to_width,
};

/// Pre-computed docked live Markdown preview ready to reserve vertical layout height and render.
pub(in crate::ui) struct ComposerPreview {
    lines: Vec<Line<'static>>,
    hidden_top: usize,
    top_rule: bool,
    focused: bool,
}

impl ComposerPreview {
    /// Total terminal rows required by this preview (optional top rule + header + content rows).
    #[must_use]
    pub(in crate::ui) fn height(&self) -> u16 {
        let content_rows = u16::try_from(self.lines.len()).unwrap_or(1).max(1);
        u16::from(self.top_rule)
            .saturating_add(1)
            .saturating_add(content_rows)
    }

    /// Renders the docked live Markdown preview inside `area`.
    pub(in crate::ui) fn render(self, frame: &mut Frame<'_>, area: Rect, state: &AppState) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        kerm_tui::fill_surface(frame, area, state.theme.surface_elevated);

        let mut y = area.y;
        if self.top_rule {
            let rule_area = Rect::new(area.x, y, area.width, 1);
            kerm_tui::render_horizontal_divider(frame, rule_area, &state.theme, false);
            y = y.saturating_add(1);
        }
        if y >= area.bottom() {
            return;
        }

        let header_area = Rect::new(area.x, y, area.width, 1);
        render_preview_header(frame, header_area, state, self.hidden_top, self.focused);
        y = y.saturating_add(1);

        let content_h = area.bottom().saturating_sub(y);
        if content_h > 0 {
            let content_area = Rect::new(area.x, y, area.width, content_h);
            frame.render_widget(Paragraph::new(self.lines), content_area);
        }
    }
}

/// Builds a [`ComposerPreview`] for the main (`in_thread = false`) or thread (`in_thread = true`)
/// composer when preview mode is enabled and the composer is writable.
#[must_use]
pub(in crate::ui) fn prepare_composer_preview(
    state: &AppState,
    in_thread: bool,
    previewing: bool,
    area: Rect,
) -> Option<ComposerPreview> {
    if previewing || area.width < 6 || area.height < 8 || state.is_composer_read_only(in_thread) {
        return None;
    }
    let (raw, focused) = if in_thread {
        let thread = state.thread.as_deref()?;
        if !thread.composer_preview {
            return None;
        }
        (
            thread.composer.lines().join("\n"),
            state.is_thread_composer_focused(),
        )
    } else {
        if !state.composer_preview {
            return None;
        }
        (
            state.composer.lines().join("\n"),
            state.is_composer_focused(),
        )
    };

    let max_content_rows = max_preview_content_rows(area.height);
    let content_width = usize::from(area.width).saturating_sub(3).max(1);
    let bar_style = preview_bar_style(&state.theme, focused);

    let (lines, hidden_top) =
        build_preview_lines(&raw, state, content_width, max_content_rows, bar_style);

    Some(ComposerPreview {
        lines,
        hidden_top,
        top_rule: state.theme.surface_elevated.is_none(),
        focused,
    })
}

const fn max_preview_content_rows(area_height: u16) -> usize {
    if area_height >= 26 {
        5
    } else if area_height >= 18 {
        3
    } else {
        1
    }
}

fn preview_bar_style(theme: &Theme, focused: bool) -> Style {
    if theme.monochrome {
        if focused {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::DIM)
        }
    } else if focused {
        Style::default().fg(theme.accent)
    } else {
        Style::default().fg(theme.accent_secondary)
    }
}

fn build_preview_lines(
    raw: &str,
    state: &AppState,
    content_width: usize,
    max_content_rows: usize,
    bar_style: Style,
) -> (Vec<Line<'static>>, usize) {
    if raw.trim().is_empty() {
        return (
            vec![placeholder_line(&state.theme, content_width, bar_style)],
            0,
        );
    }

    let prepared = prepare_chat_markdown(raw);
    let md_opts = MarkdownOptions {
        compact_links: state.osc8_hyperlinks,
        table_width: Some(u16::try_from(content_width).unwrap_or(u16::MAX)),
        highlight_chat_tokens: true,
        code_line_numbers: state.code_line_numbers,
    };
    let rendered = render_markdown_with_links(&prepared, &state.theme, md_opts);
    let mut all_lines = Vec::new();

    for md_line in rendered {
        if md_line.kind.is_non_wrapping() {
            let mut spans = vec![Span::styled("▎ ", bar_style)];
            spans.extend(md_line.spans.into_iter().map(|ls| ls.span));
            all_lines.push(Line::from(spans));
        } else {
            for row in wrap_linked_spans_detailed(md_line.spans, content_width) {
                let mut spans = vec![Span::styled("▎ ", bar_style)];
                spans.extend(row.spans.into_iter().map(|ls| ls.span));
                all_lines.push(Line::from(spans));
            }
        }
    }

    if all_lines.is_empty() {
        return (
            vec![placeholder_line(&state.theme, content_width, bar_style)],
            0,
        );
    }

    let visible = all_lines.len().min(max_content_rows);
    let hidden_top = all_lines.len().saturating_sub(visible);
    let visible_lines = all_lines.split_off(hidden_top);
    (visible_lines, hidden_top)
}

fn placeholder_line(theme: &Theme, content_width: usize, bar_style: Style) -> Line<'static> {
    let text = truncate_to_width(&t!("composer.preview_empty"), content_width);
    let mut style = Style::default().fg(theme.text_muted);
    if theme.monochrome {
        style = style.add_modifier(Modifier::DIM);
    }
    Line::from(vec![
        Span::styled("▎ ", bar_style),
        Span::styled(text, style),
    ])
}

fn render_preview_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    hidden_top: usize,
    focused: bool,
) {
    let theme = &state.theme;
    let bar_style = preview_bar_style(theme, focused);
    let title_style = if theme.monochrome {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD)
    };
    let mut muted_style = Style::default().fg(theme.text_muted);
    if theme.monochrome {
        muted_style = muted_style.add_modifier(Modifier::DIM);
    }

    let title = t!("composer.preview_title").into_owned();
    let mut spans = vec![
        Span::styled("▎ ", bar_style),
        Span::styled(title, title_style),
    ];
    if hidden_top > 0 {
        let trunc = t!("composer.preview_truncated", count = hidden_top).into_owned();
        spans.push(Span::styled(format!("  {trunc}"), muted_style));
    }

    let left_w: usize = spans.iter().map(Span::width).sum();
    if let Some(key_hint) = state
        .keymap
        .composer
        .primary_key(ChatComposerAction::ToggleMarkdownPreview)
    {
        let hint_w = Span::raw(&key_hint).width();
        let total_w = usize::from(area.width);
        if left_w + 2 + hint_w < total_w {
            let gap = total_w.saturating_sub(left_w + hint_w + 1);
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(Span::styled(key_hint, muted_style));
        }
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
