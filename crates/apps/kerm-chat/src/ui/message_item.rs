//! Single-post block rendering (author header, `(edited)`, Markdown body, attachments, reactions).

use kerm_chat_api::models::post::{FileInfo, Post};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    format::{
        format_hhmm, pad_inline_emojis, replace_shortcodes, sanitize_multiline_text,
        sanitize_terminal_text,
    },
    state::AppState,
};

/// Display width of the left gutter (`"  ▎ "` or `"  ┃ "`).
const GUTTER_WIDTH: usize = 4;

/// Rendering options for a single post block inside a channel or thread stream.
#[derive(Debug, Clone, Copy)]
pub(super) struct PostRenderOptions {
    pub(super) grouped: bool,
    pub(super) selected: bool,
    pub(super) max_width: u16,
    pub(super) show_reply_badge: bool,
}

#[derive(Clone, Copy)]
struct Gutter {
    glyph: &'static str,
    color: Color,
}

impl Gutter {
    const fn for_post(selected: bool, nick_color: Color, accent: Color) -> Self {
        if selected {
            Self {
                glyph: "  ┃ ",
                color: accent,
            }
        } else {
            Self {
                glyph: "  ▎ ",
                color: nick_color,
            }
        }
    }
}

/// Appends the rendered lines for a single post (`post`) into `lines`.
pub(super) fn append_post_lines(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    opts: PostRenderOptions,
    state: &AppState,
) {
    let time_str = format_hhmm(post.create_at);
    let body_width = usize::from(opts.max_width)
        .saturating_sub(GUTTER_WIDTH)
        .max(8);
    if post.is_system() {
        append_system_post(lines, post, &time_str, body_width, state);
        return;
    }

    let author = sanitize_terminal_text(&resolve_author(post, state));
    let nick_color = state.theme.nick_color(&author);
    let gutter = Gutter::for_post(opts.selected, nick_color, state.theme.accent);
    let is_edited = post.edit_at.is_some_and(|ts| ts > 0);
    if !opts.grouped {
        lines.push(build_author_header(
            &author,
            &time_str,
            is_edited,
            gutter.glyph,
            gutter.color,
            nick_color,
            opts.selected,
            state,
        ));
    }

    let body = pad_inline_emojis(&sanitize_multiline_text(&replace_shortcodes(&post.message)));
    let rendered = tui_markdown::from_str(&body);
    let edited_tag = (opts.grouped && is_edited).then(|| t!("messages.edited").into_owned());
    append_markdown_body(
        lines,
        gutter.glyph,
        gutter.color,
        edited_tag.as_deref(),
        state.theme.text_muted,
        body_width,
        rendered.lines,
    );
    append_post_footer(
        lines,
        post,
        gutter,
        (opts.show_reply_badge, body_width),
        state,
    );
}

fn append_system_post(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    time_str: &str,
    body_width: usize,
    state: &AppState,
) {
    let body = sanitize_terminal_text(&replace_shortcodes(&post.message));
    let muted = Style::default().fg(state.theme.text_muted);
    let text = Span::styled(format!("{body}  ({time_str})"), muted);
    for (idx, row) in wrap_styled_spans(vec![text], body_width)
        .into_iter()
        .enumerate()
    {
        let prefix = if idx == 0 { "  · " } else { "    " };
        let mut spans = vec![Span::styled(prefix, muted)];
        spans.extend(row);
        lines.push(Line::from(spans));
    }
}

fn append_post_footer(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    gutter: Gutter,
    footer_opts: (bool, usize),
    state: &AppState,
) {
    let (show_reply_badge, body_width) = footer_opts;
    append_attachments(lines, post, gutter, body_width, state);
    append_reactions(lines, post, gutter.glyph, gutter.color, state);
    if show_reply_badge {
        append_reply_badge(lines, post, gutter.glyph, gutter.color, state);
    }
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
    reason = "private body builder grouping pre-computed bar, width, and optional edited suffix"
)]
fn append_markdown_body(
    out: &mut Vec<Line<'static>>,
    bar_glyph: &'static str,
    bar_color: Color,
    edited_suffix: Option<&str>,
    muted_color: Color,
    body_width: usize,
    md_lines: Vec<Line<'_>>,
) {
    let last_idx = md_lines.len().saturating_sub(1);
    for (idx, line) in md_lines.into_iter().enumerate() {
        let mut raw_spans: Vec<Span<'static>> = line
            .spans
            .into_iter()
            .map(|span| Span::styled(span.content.into_owned(), span.style))
            .collect();
        if idx == last_idx
            && let Some(tag) = edited_suffix
        {
            raw_spans.push(Span::styled(
                format!("  {tag}"),
                Style::default().fg(muted_color),
            ));
        }
        for wrapped in wrap_styled_spans(raw_spans, body_width) {
            let mut spans = vec![Span::styled(bar_glyph, Style::default().fg(bar_color))];
            spans.extend(wrapped);
            out.push(Line::from(spans));
        }
    }
}

/// Wraps a sequence of styled spans to `max_w` display columns on word boundaries while preserving
/// each span's style, so continuation lines keep the left gutter (`  ▎ ` / `  ┃ `).
fn wrap_styled_spans(spans: Vec<Span<'static>>, max_w: usize) -> Vec<Vec<Span<'static>>> {
    if spans.is_empty() {
        return vec![Vec::new()];
    }
    let mut rows: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut col = 0_usize;

    for span in spans {
        let style = span.style;
        for token in split_words_preserving_spaces(span.content.as_ref()) {
            let token_w = Span::raw(token).width();
            let is_space = token.chars().all(char::is_whitespace);
            if col > 0 && col + token_w > max_w {
                if is_space {
                    continue;
                }
                rows.push(Vec::new());
                col = 0;
            }
            if token_w > max_w && !is_space {
                push_hard_wrapped(&mut rows, &mut col, token, style, max_w);
            } else if let Some(row) = rows.last_mut() {
                row.push(Span::styled(token.to_owned(), style));
                col += token_w;
            }
        }
    }
    rows
}

fn push_hard_wrapped(
    rows: &mut Vec<Vec<Span<'static>>>,
    col: &mut usize,
    token: &str,
    style: Style,
    max_w: usize,
) {
    let mut chunk = String::new();
    let mut chunk_w = 0_usize;
    for ch in token.chars() {
        let mut utf8 = [0_u8; 4];
        let ch_w = Span::raw(&*ch.encode_utf8(&mut utf8)).width();
        if *col + chunk_w + ch_w > max_w && (!chunk.is_empty() || *col > 0) {
            if !chunk.is_empty()
                && let Some(row) = rows.last_mut()
            {
                row.push(Span::styled(std::mem::take(&mut chunk), style));
            }
            rows.push(Vec::new());
            *col = 0;
            chunk_w = 0;
        }
        chunk.push(ch);
        chunk_w += ch_w;
    }
    if !chunk.is_empty()
        && let Some(row) = rows.last_mut()
    {
        row.push(Span::styled(chunk, style));
        *col += chunk_w;
    }
}

fn split_words_preserving_spaces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (idx, ch) in text.char_indices() {
        let sp = ch.is_whitespace();
        if idx > start && sp != in_space {
            out.push(&text[start..idx]);
            start = idx;
        }
        in_space = sp;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn append_attachments(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    for file in &metadata.files {
        let size_suffix = file
            .size
            .filter(|&s| s > 0)
            .map(|s| format!(" · {}", crate::attachments::format_byte_size(s)));
        let suffix_w = size_suffix.as_deref().map_or(0, |s| Span::raw(s).width());
        let label_max = body_width.saturating_sub(suffix_w).max(8);
        let label = super::sidebar::truncate_to_width(&format_file_placeholder(file), label_max);
        let mut spans = vec![
            Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
            Span::styled(label, Style::default().fg(state.theme.accent_secondary)),
        ];
        if let Some(suffix) = size_suffix {
            spans.push(Span::styled(
                suffix,
                Style::default().fg(state.theme.text_muted),
            ));
        }
        lines.push(Line::from(spans));
    }
    append_embeds(lines, &metadata.embeds, gutter, body_width, state);
}

fn append_embeds(
    lines: &mut Vec<Line<'static>>,
    embeds: &[kerm_chat_api::models::post::PostEmbed],
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let card_width = body_width.saturating_sub(2).max(8);
    for embed in embeds {
        let title = embed
            .data
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(sanitize_terminal_text)
            .filter(|s| !s.trim().is_empty());
        let Some(title) = title else {
            continue;
        };
        let site = embed
            .data
            .get("site_name")
            .and_then(serde_json::Value::as_str)
            .map(sanitize_terminal_text)
            .filter(|s| !s.trim().is_empty());
        let has_thumb = embed
            .data
            .get("images")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|arr| !arr.is_empty());

        let short_title = super::sidebar::truncate_to_width(&title, card_width);
        lines.push(Line::from(vec![
            Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
            Span::styled("┃ ", Style::default().fg(state.theme.accent_secondary)),
            Span::styled(
                short_title,
                Style::default()
                    .fg(state.theme.text)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        if site.is_some() || has_thumb {
            let mut meta_parts = Vec::new();
            if let Some(site_name) = site {
                meta_parts.push(site_name);
            }
            if has_thumb {
                meta_parts.push("🖼".to_owned());
            }
            let meta = super::sidebar::truncate_to_width(&meta_parts.join(" · "), card_width);
            lines.push(Line::from(vec![
                Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
                Span::styled("┃ ", Style::default().fg(state.theme.accent_secondary)),
                Span::styled(meta, Style::default().fg(state.theme.text_muted)),
            ]));
        }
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
