//! Revision preview pane (Diff and Full Markdown views) for `Overlay::EditHistory`.

use kerm_chat_core::edit_history::{
    DiffLine, DiffTag, PostRevision, compute_revision_diff, previous_revision,
};
use kerm_tui::{
    LinkedSpan, MarkdownOptions, Theme, render_markdown_with_links, truncate_to_width,
    wrap_linked_spans_detailed,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    format::{format_scheduled_timestamp, prepare_chat_markdown, sanitize_terminal_text},
    state::{AppState, EditHistoryModalState, EditHistoryPreviewMode},
};

/// Renders the revision header and scrollable Diff or Full content pane.
pub(super) fn render_preview_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    let Some(selected) = modal.selected_revision() else {
        return;
    };
    let prev = previous_revision(&modal.revisions, modal.selected);
    let chunks = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).split(area);

    render_preview_header(
        frame,
        chunks[0],
        (selected, prev),
        modal.preview_mode,
        &state.theme,
    );

    let width = usize::from(chunks[1].width).max(1);
    let lines = match (modal.preview_mode, prev) {
        (EditHistoryPreviewMode::Diff, Some(previous)) => {
            build_diff_lines(&previous.message, &selected.message, width, &state.theme)
        }
        _ => build_full_lines(
            &selected.message,
            width,
            &state.theme,
            state.osc8_hyperlinks,
        ),
    };

    let visible_height = usize::from(chunks[1].height);
    let max_scroll = lines.len().saturating_sub(visible_height);
    let mut regions = state.layout.get();
    regions.overlay_preview = area;
    regions.overlay_max_scroll = u16::try_from(max_scroll).unwrap_or(u16::MAX);
    state.layout.set(regions);

    let scroll = modal.preview_scroll.min(max_scroll);
    let end = (scroll + visible_height).min(lines.len());
    frame.render_widget(Paragraph::new(lines[scroll..end].to_vec()), chunks[1]);
}

fn render_preview_header(
    frame: &mut Frame<'_>,
    area: Rect,
    (selected, prev): (&PostRevision, Option<&PostRevision>),
    mode: EditHistoryPreviewMode,
    theme: &Theme,
) {
    let ts = format_scheduled_timestamp(selected.timestamp_ms);
    let header = match (mode, prev) {
        (EditHistoryPreviewMode::Diff, Some(previous)) => {
            format!(
                "v{} → v{} · {ts}",
                previous.version_number, selected.version_number
            )
        }
        (EditHistoryPreviewMode::Diff, None) => {
            format!(
                "v{} · {} · {ts}",
                selected.version_number,
                t!("edit_history.badge_original")
            )
        }
        (EditHistoryPreviewMode::Full, _) => format!("v{} · {ts}", selected.version_number),
    };
    let text = truncate_to_width(&header, usize::from(area.width));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            text,
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::BOLD),
        ))),
        area,
    );
}

fn build_diff_lines(
    previous: &str,
    selected: &str,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let diff = compute_revision_diff(previous, selected);
    if diff.lines.is_empty() {
        return vec![empty_message_line(theme)];
    }
    let mut out = Vec::with_capacity(diff.lines.len());
    for line in &diff.lines {
        append_wrapped_diff_line(&mut out, line, width, theme);
    }
    out
}

fn append_wrapped_diff_line(
    out: &mut Vec<Line<'static>>,
    line: &DiffLine,
    width: usize,
    theme: &Theme,
) {
    let (prefix, base_style, emph_style) = match line.tag {
        DiffTag::Equal => (
            "  ",
            Style::default().fg(theme.text),
            Style::default().fg(theme.text),
        ),
        DiffTag::Delete => (
            "- ",
            Style::default().fg(theme.error),
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        ),
        DiffTag::Insert => (
            "+ ",
            Style::default().fg(theme.status_online),
            Style::default()
                .fg(theme.status_online)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        ),
    };

    let linked: Vec<LinkedSpan> = line
        .spans
        .iter()
        .filter_map(|seg| {
            let clean = sanitize_terminal_text(&seg.text);
            (!clean.is_empty()).then(|| {
                let style = if seg.emphasized {
                    emph_style
                } else {
                    base_style
                };
                LinkedSpan {
                    span: Span::styled(clean, style),
                    link_url: None,
                }
            })
        })
        .collect();

    if linked.is_empty() {
        out.push(Line::from(Span::styled(prefix.to_owned(), base_style)));
        return;
    }

    let content_budget = width.saturating_sub(2).max(1);
    for wrow in wrap_linked_spans_detailed(linked, content_budget) {
        let mut spans = Vec::with_capacity(wrow.spans.len() + 1);
        spans.push(Span::styled(prefix.to_owned(), base_style));
        spans.extend(wrow.spans.into_iter().map(|ls| ls.span));
        out.push(Line::from(spans));
    }
}

fn build_full_lines(
    message: &str,
    width: usize,
    theme: &Theme,
    osc8_hyperlinks: bool,
) -> Vec<Line<'static>> {
    if message.trim().is_empty() {
        return vec![empty_message_line(theme)];
    }
    let opts = MarkdownOptions {
        compact_links: osc8_hyperlinks,
        table_width: Some(u16::try_from(width).unwrap_or(u16::MAX)),
        highlight_chat_tokens: true,
        code_line_numbers: false,
    };
    let rendered = render_markdown_with_links(&prepare_chat_markdown(message), theme, opts);
    let mut out = Vec::new();
    for row in rendered {
        let wrapped = wrap_linked_spans_detailed(row.spans, width);
        for wrow in wrapped {
            let spans: Vec<Span<'static>> = wrow.spans.into_iter().map(|ls| ls.span).collect();
            out.push(Line::from(spans));
        }
    }
    if out.is_empty() {
        out.push(empty_message_line(theme));
    }
    out
}

fn empty_message_line(theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        t!("edit_history.empty_message").into_owned(),
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::ITALIC),
    ))
}
