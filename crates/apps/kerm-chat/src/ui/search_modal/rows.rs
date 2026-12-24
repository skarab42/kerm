//! Two-line result row rendering and search-term snippet highlighting for the Search & Saved modal.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::search::extract_highlight_terms;
use kerm_tui::{Theme, format_date, format_inline_text, highlight_spans, truncate_to_width};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, SearchModalState, SearchTab},
    ui::{message_item::resolve_author, overlays::render_two_line_modal_rows},
};

pub(super) fn render_post_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
    visible: &[&Post],
) {
    render_two_line_modal_rows(
        frame,
        area,
        state,
        (visible, modal.selected),
        |lines, post, is_selected, width| {
            append_result_item(lines, post, (is_selected, width), (state, modal));
        },
    );
}

fn append_result_item(
    out: &mut Vec<Line<'static>>,
    post: &Post,
    (selected, width): (bool, usize),
    (state, modal): (&AppState, &SearchModalState),
) {
    let theme = &state.theme;
    let channel = sanitize_terminal_text(&state.channel_display_target(post.channel_id));
    let author = resolve_author(post, state).name;
    let date = format_date(i64::try_from(post.create_at).unwrap_or(i64::MAX));
    let thread_cue = if post.root_id.is_some() { " ↳" } else { "" };

    let header_raw = if channel.is_empty() {
        format!("{author} · {date}{thread_cue}")
    } else {
        format!("{channel} · {author} · {date}{thread_cue}")
    };
    let header_text = truncate_to_width(&header_raw, width.saturating_sub(2));

    let raw_body = if post.message.trim().is_empty() {
        post.attachment_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    let single_line = raw_body.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview_text =
        truncate_to_width(&format_inline_text(&single_line), width.saturating_sub(4));

    let terms = if modal.tab == SearchTab::Search {
        extract_highlight_terms(
            &modal.submitted_query,
            modal.matches.get(&post.id).map(Vec::as_slice),
        )
    } else {
        Vec::new()
    };

    out.push(build_header_line(header_text, selected, theme));
    out.push(build_preview_line(&preview_text, &terms, selected, theme));
}

fn build_header_line(header_text: String, selected: bool, theme: &Theme) -> Line<'static> {
    if selected {
        let sel = theme.selection_style().add_modifier(Modifier::BOLD);
        Line::from(vec![
            Span::styled("▎ ", sel),
            Span::styled(header_text, sel),
        ])
    } else {
        Line::from(vec![
            Span::raw("  "),
            Span::styled(header_text, Style::default().fg(theme.text_muted)),
        ])
    }
}

fn build_preview_line(
    preview_text: &str,
    terms: &[String],
    selected: bool,
    theme: &Theme,
) -> Line<'static> {
    let (prefix, base_style, hi_style) = if selected {
        let sel = theme.selection_style();
        (
            Span::styled("▎   ", sel),
            sel,
            sel.add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        )
    } else {
        let hi = if theme.monochrome {
            Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        };
        (Span::raw("    "), Style::default().fg(theme.text), hi)
    };
    let mut spans = vec![prefix];
    spans.extend(
        highlight_spans(preview_text, terms, base_style, hi_style)
            .into_iter()
            .map(|span| Span::styled(span.content.into_owned(), span.style)),
    );
    Line::from(spans)
}
