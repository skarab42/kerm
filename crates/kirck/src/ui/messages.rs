//! Modern Charm-style author-grouped message stream with `tui-markdown` and emojis.

use kchat_api::models::post::{FileInfo, Post};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;
use uuid::Uuid;

use crate::{
    format::{
        format_date, format_hhmm, replace_shortcodes, sanitize_multiline_text,
        sanitize_terminal_text,
    },
    state::{AppState, LoadStatus, PaginationState},
};

/// Maximum gap (5 minutes) to group consecutive messages from the same author under one header.
const AUTHOR_GROUP_WINDOW_MS: u64 = 5 * 60 * 1_000;

/// Renders the frameless author-grouped message stream into `area`.
pub(crate) fn render_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.load_status == LoadStatus::LoadingMessages {
        render_loading_notice(frame, area, &t!("messages.loading"), state);
        return;
    }

    if state.active_channel_id.is_none() {
        render_notice(frame, area, &t!("messages.select_channel"), None, state);
        return;
    }

    if state.posts.is_empty() {
        state.last_max_scroll.set(0);
        let hint = t!("messages.empty_hint").into_owned();
        render_notice(frame, area, &t!("messages.empty"), Some(&hint), state);
        return;
    }

    refresh_stream_cache(state, area.width);
    let cache = state.render_cache.borrow();
    let max_scroll = cache.total_lines.saturating_sub(area.height);
    state.last_max_scroll.set(max_scroll);

    let clamped_offset = state.scroll_from_bottom.min(max_scroll);
    let top_line = max_scroll.saturating_sub(clamped_offset);

    let borrowed = borrow_lines(&cache.lines);
    let wrapped = Paragraph::new(borrowed)
        .wrap(Wrap { trim: false })
        .scroll((top_line, 0));
    frame.render_widget(wrapped, area);
}

fn refresh_stream_cache(state: &AppState, width: u16) {
    let mut cache = state.render_cache.borrow_mut();
    if cache.revision != state.posts_revision || cache.width != width {
        cache.lines = build_stream_lines(state, width);
        let borrowed = borrow_lines(&cache.lines);
        let count = Paragraph::new(borrowed)
            .wrap(Wrap { trim: false })
            .line_count(width);
        cache.total_lines = u16::try_from(count).unwrap_or(u16::MAX);
        cache.revision = state.posts_revision;
        cache.width = width;
    }
}

fn borrow_lines<'a>(lines: &'a [Line<'static>]) -> Vec<Line<'a>> {
    lines
        .iter()
        .map(|line| Line {
            spans: line
                .spans
                .iter()
                .map(|span| Span::styled(span.content.as_ref(), span.style))
                .collect(),
            style: line.style,
            alignment: line.alignment,
        })
        .collect()
}

fn render_loading_notice(frame: &mut Frame<'_>, area: Rect, message: &str, state: &AppState) {
    let spin = crate::ui::spinner_glyph(state.spinner_frame);
    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled(
                format!("  {spin} "),
                Style::default().fg(state.theme.accent),
            ),
            Span::styled(
                message.to_owned(),
                Style::default().fg(state.theme.text_muted),
            ),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_notice(
    frame: &mut Frame<'_>,
    area: Rect,
    message: &str,
    hint: Option<&str>,
    state: &AppState,
) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!("  {message}"),
            Style::default().fg(state.theme.text_muted),
        )),
    ];
    if let Some(sub) = hint {
        lines.push(Line::from(Span::styled(
            format!("  {sub}"),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::DIM),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn build_stream_lines(state: &AppState, width: u16) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if state.pagination == PaginationState::Loading {
        lines.push(centered_divider(
            &t!("messages.loading_older"),
            width,
            state,
        ));
    } else if state.pagination == PaginationState::Exhausted && state.has_limitation {
        lines.push(centered_divider(&t!("messages.plan_limit"), width, state));
    }

    let mut current_day = String::new();
    let mut last_author: Option<(Uuid, u64)> = None;

    for post in &state.posts {
        let day = format_date(post.create_at);
        if day != current_day {
            if !lines.is_empty() {
                lines.push(Line::raw(""));
            }
            lines.push(centered_divider(&day, width, state));
            current_day = day;
            last_author = None;
        }

        let same_group = !post.is_system()
            && last_author.is_some_and(|(prev_user, prev_ts)| {
                prev_user == post.user_id
                    && post.create_at.saturating_sub(prev_ts) <= AUTHOR_GROUP_WINDOW_MS
            });

        append_post_lines(&mut lines, post, same_group, state);
        last_author = if post.is_system() {
            None
        } else {
            Some((post.user_id, post.create_at))
        };
    }

    lines.push(Line::raw(""));
    lines
}

fn centered_divider(label: &str, width: u16, state: &AppState) -> Line<'static> {
    let usable = usize::from(width.saturating_sub(4));
    let text = format!(" {label} ");
    let side = usable.saturating_sub(Span::raw(&text).width()) / 2;
    let bar = "─".repeat(side.min(18));
    Line::from(Span::styled(
        format!("  {bar}{text}{bar}"),
        Style::default().fg(state.theme.text_muted),
    ))
}

fn append_post_lines(lines: &mut Vec<Line<'static>>, post: &Post, grouped: bool, state: &AppState) {
    let time_str = format_hhmm(post.create_at);
    if post.is_system() {
        lines.push(Line::raw(""));
        let body = sanitize_terminal_text(&replace_shortcodes(&post.message));
        lines.push(Line::from(Span::styled(
            format!("  · {body}  ({time_str})"),
            Style::default().fg(state.theme.text_muted),
        )));
        return;
    }

    let author = sanitize_terminal_text(&resolve_author(post, state));
    let nick_color = state.theme.nick_color(&author);

    if !grouped {
        if !lines.is_empty() {
            lines.push(Line::raw(""));
        }
        lines.push(Line::from(vec![
            Span::styled("  ▎ ", Style::default().fg(nick_color)),
            Span::styled(
                author,
                Style::default().fg(nick_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {time_str}"),
                Style::default().fg(state.theme.text_muted),
            ),
        ]));
    }

    let body = sanitize_multiline_text(&replace_shortcodes(&post.message));
    let rendered = tui_markdown::from_str(&body);
    append_markdown_body(lines, nick_color, rendered.lines);
    append_attachments(lines, post, nick_color, state);

    if post.reply_count > 0 {
        let badge = t!("messages.replies_badge", count = post.reply_count).into_owned();
        lines.push(Line::from(vec![
            Span::styled("  ▎ ", Style::default().fg(nick_color)),
            Span::styled(
                format!("↳ {badge}"),
                Style::default().fg(state.theme.accent_secondary),
            ),
        ]));
    }
}

fn append_markdown_body(out: &mut Vec<Line<'static>>, bar_color: Color, md_lines: Vec<Line<'_>>) {
    for line in md_lines {
        let mut spans = vec![Span::styled("  ▎ ", Style::default().fg(bar_color))];
        spans.extend(
            line.spans
                .into_iter()
                .map(|span| Span::styled(span.content.into_owned(), span.style)),
        );
        out.push(Line::from(spans));
    }
}

fn append_attachments(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    bar_color: Color,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    for file in &metadata.files {
        lines.push(Line::from(vec![
            Span::styled("  ▎ ", Style::default().fg(bar_color)),
            Span::styled(
                format_file_placeholder(file),
                Style::default().fg(state.theme.text_muted),
            ),
        ]));
    }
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
