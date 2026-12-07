//! Single-post block rendering (author header, `(edited)`, Markdown body, attachments, reactions).

use kchat_api::models::post::{FileInfo, Post};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    format::{format_hhmm, replace_shortcodes, sanitize_multiline_text, sanitize_terminal_text},
    state::AppState,
};

/// Appends the rendered lines for a single post (`post`) into `lines`.
pub(super) fn append_post_lines(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    grouped: bool,
    selected: bool,
    state: &AppState,
) {
    let time_str = format_hhmm(post.create_at);
    if post.is_system() {
        let body = sanitize_terminal_text(&replace_shortcodes(&post.message));
        lines.push(Line::from(Span::styled(
            format!("  · {body}  ({time_str})"),
            Style::default().fg(state.theme.text_muted),
        )));
        return;
    }

    let author = sanitize_terminal_text(&resolve_author(post, state));
    let nick_color = state.theme.nick_color(&author);
    let (bar_glyph, bar_color) = if selected {
        ("  ┃ ", state.theme.accent)
    } else {
        ("  ▎ ", nick_color)
    };

    let is_edited = post.edit_at.is_some_and(|ts| ts > 0);
    if !grouped {
        lines.push(build_author_header(
            &author, &time_str, is_edited, bar_glyph, bar_color, nick_color, selected, state,
        ));
    }

    let body = sanitize_multiline_text(&replace_shortcodes(&post.message));
    let rendered = tui_markdown::from_str(&body);
    let body_bg = selected.then(|| state.theme.selection_style());
    let edited_tag = (grouped && is_edited).then(|| t!("messages.edited").into_owned());
    append_markdown_body(
        lines,
        bar_glyph,
        bar_color,
        body_bg,
        edited_tag.as_deref(),
        state.theme.text_muted,
        rendered.lines,
    );
    append_attachments(lines, post, bar_glyph, bar_color, state);
    append_reactions(lines, post, bar_glyph, bar_color, state);
    append_reply_badge(lines, post, bar_glyph, bar_color, state);
}

#[expect(
    clippy::too_many_arguments,
    reason = "private header builder grouping pre-computed style tokens for a single post"
)]
fn build_author_header(
    author: &str,
    time_str: &str,
    is_edited: bool,
    bar_glyph: &'static str,
    bar_color: Color,
    nick_color: Color,
    selected: bool,
    state: &AppState,
) -> Line<'static> {
    let header_style = if selected {
        state.theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(nick_color).add_modifier(Modifier::BOLD)
    };
    let mut header = vec![
        Span::styled(bar_glyph, Style::default().fg(bar_color)),
        Span::styled(author.to_owned(), header_style),
        Span::styled(
            format!("  {time_str}"),
            Style::default().fg(state.theme.text_muted),
        ),
    ];
    if is_edited {
        header.push(Span::styled(
            format!("  {}", t!("messages.edited")),
            Style::default().fg(state.theme.text_muted),
        ));
    }
    Line::from(header)
}

fn append_reply_badge(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    if post.reply_count > 0 {
        let badge = t!("messages.replies_badge", count = post.reply_count).into_owned();
        lines.push(Line::from(vec![
            Span::styled(bar_glyph, Style::default().fg(bar_color)),
            Span::styled(
                format!("↳ {badge}"),
                Style::default().fg(state.theme.accent_secondary),
            ),
        ]));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "private body builder grouping pre-computed bar, selection, and optional edited suffix"
)]
fn append_markdown_body(
    out: &mut Vec<Line<'static>>,
    bar_glyph: &'static str,
    bar_color: Color,
    selected_style: Option<Style>,
    edited_suffix: Option<&str>,
    muted_color: Color,
    md_lines: Vec<Line<'_>>,
) {
    let last_idx = md_lines.len().saturating_sub(1);
    for (idx, line) in md_lines.into_iter().enumerate() {
        let mut spans = vec![Span::styled(bar_glyph, Style::default().fg(bar_color))];
        spans.extend(line.spans.into_iter().map(|span| {
            let style = selected_style.map_or(span.style, |sel| span.style.patch(sel));
            Span::styled(span.content.into_owned(), style)
        }));
        if idx == last_idx
            && let Some(tag) = edited_suffix
        {
            spans.push(Span::styled(
                format!("  {tag}"),
                Style::default().fg(muted_color),
            ));
        }
        out.push(Line::from(spans));
    }
}

fn append_attachments(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    for file in &metadata.files {
        lines.push(Line::from(vec![
            Span::styled(bar_glyph, Style::default().fg(bar_color)),
            Span::styled(
                format_file_placeholder(file),
                Style::default().fg(state.theme.text_muted),
            ),
        ]));
    }
}

fn append_reactions(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    if metadata.reactions.is_empty() {
        return;
    }
    let me_id = state.me.as_ref().map(|m| m.id);
    let mut grouped: Vec<(&str, usize, bool)> = Vec::new();
    for react in &metadata.reactions {
        let is_me = me_id == Some(react.user_id);
        if let Some(slot) = grouped.iter_mut().find(|(n, _, _)| *n == react.emoji_name) {
            slot.1 += 1;
            slot.2 |= is_me;
        } else {
            grouped.push((react.emoji_name.as_str(), 1, is_me));
        }
    }

    let mut spans = vec![Span::styled(bar_glyph, Style::default().fg(bar_color))];
    for (idx, (name, count, is_me)) in grouped.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let glyph = emojis::get_by_shortcode(name).map_or_else(
            || format!(":{}:", sanitize_terminal_text(name)),
            |e| sanitize_terminal_text(e.as_str()),
        );
        let style = if is_me {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        spans.push(Span::styled(format!("{glyph}  {count}"), style));
    }
    lines.push(Line::from(spans));
}

fn format_file_placeholder(file: &FileInfo) -> String {
    let safe_name = sanitize_terminal_text(&file.name);
    let is_image = file
        .mime_type
        .as_deref()
        .is_some_and(|mime| mime.starts_with("image/"));
    if is_image {
        t!("messages.attachment_image", name = safe_name.as_str()).into_owned()
    } else {
        t!("messages.attachment_file", name = safe_name.as_str()).into_owned()
    }
}

fn resolve_author(post: &Post, state: &AppState) -> String {
    if let Some(me) = &state.me
        && me.id == post.user_id
    {
        return me.display_label().to_owned();
    }

    state.users.get(&post.user_id).map_or_else(
        || t!("messages.unknown_author").into_owned(),
        |user| user.display_label().to_owned(),
    )
}
