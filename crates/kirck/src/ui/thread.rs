//! Frameless Charm-style Thread panel (split pane on wide terminals, dedicated view on narrow).

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    message_item::{PostRenderOptions, append_post_lines},
    render_horizontal_divider,
    sidebar::truncate_to_width,
    spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane, ThreadState},
};

/// Minimum terminal width for rendering the Thread panel side-by-side next to the chat column.
pub(crate) const THREAD_SPLIT_MIN_WIDTH: u16 = 110;

/// Maximum gap (5 minutes) to group consecutive replies from the same author under one header.
const AUTHOR_GROUP_WINDOW_MS: u64 = 5 * 60 * 1_000;

/// Renders the open Thread panel (header, root post + replies stream, and dedicated composer).
pub(crate) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, is_narrow: bool) {
    let Some(thread) = state.thread.as_deref() else {
        return;
    };

    let composer_lines = u16::try_from(thread.composer.lines().len().clamp(1, 4)).unwrap_or(1);
    let composer_height = composer_lines.saturating_add(1);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),               // thread header + rule
            Constraint::Min(4),                  // root post + reply stream
            Constraint::Length(1),               // focus rule above thread composer
            Constraint::Length(composer_height), // dedicated thread reply composer
        ])
        .split(area);

    record_thread_regions(state, area, sections[1], sections[3]);
    render_header(frame, sections[0], state, thread, is_narrow);
    render_stream(frame, sections[1], state, thread);

    let composer_focused = state.focus == FocusPane::ThreadComposer;
    render_horizontal_divider(frame, sections[2], &state.theme, composer_focused);
    render_composer(frame, sections[3], thread);
}

fn record_thread_regions(state: &AppState, area: Rect, stream: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.thread_area = area;
    regions.thread_stream = stream;
    regions.thread_composer = composer;
    state.layout.set(regions);
}

fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    is_narrow: bool,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let hint = if is_narrow {
        t!("thread.back_hint").into_owned()
    } else {
        t!("thread.close_hint").into_owned()
    };
    let title = build_header_title(state, thread, is_narrow);
    let hint_w = Span::raw(&hint).width();
    let max_left = usize::from(rows[0].width).saturating_sub(hint_w + 4);
    let trimmed_left = truncate_to_width(&title, max_left);
    let left_w = Span::raw(&trimmed_left).width();
    let pad = usize::from(rows[0].width).saturating_sub(left_w + hint_w + 3);

    let line = Line::from(vec![
        Span::styled(
            format!("  {trimmed_left}"),
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
        Span::styled(hint, Style::default().fg(state.theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(line), rows[0]);

    let stream_focused = state.focus == FocusPane::ThreadMessages;
    render_horizontal_divider(frame, rows[1], &state.theme, stream_focused);
}

fn build_header_title(state: &AppState, thread: &ThreadState, is_narrow: bool) -> String {
    let thread_word = t!("thread.title");
    if is_narrow {
        let ch = state.active_channel().map_or_else(
            || "#".to_owned(),
            |entry| sanitize_terminal_text(&entry.display_target()),
        );
        format!("← {ch} / {thread_word}")
    } else {
        let count = thread.reply_count();
        if count == 0 {
            format!("↳ {thread_word}")
        } else {
            let suffix = format_replies_label(count);
            format!("↳ {thread_word} · {suffix}")
        }
    }
}

fn render_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState, thread: &ThreadState) {
    refresh_thread_cache(state, thread, area.width);
    let cache = thread.render_cache.borrow();
    let max_scroll = cache.total_lines.saturating_sub(area.height);
    thread.last_max_scroll.set(max_scroll);

    let clamped_offset = thread.scroll_from_bottom.min(max_scroll);
    let top_line = max_scroll.saturating_sub(clamped_offset);

    frame.render_widget(Clear, area);
    let borrowed = borrow_lines(&cache.lines);
    let wrapped = Paragraph::new(borrowed)
        .wrap(Wrap { trim: false })
        .scroll((top_line, 0));
    frame.render_widget(wrapped, area);
}

fn refresh_thread_cache(state: &AppState, thread: &ThreadState, width: u16) {
    let mut cache = thread.render_cache.borrow_mut();
    let dirty = cache.revision != thread.posts_revision || cache.width != width || thread.loading;
    if dirty {
        let (lines, total_lines) = build_thread_lines(state, thread, width);
        cache.lines = lines;
        cache.total_lines = total_lines;
        cache.revision = thread.posts_revision;
        cache.width = width;
    }
}

fn build_thread_lines(
    state: &AppState,
    thread: &ThreadState,
    width: u16,
) -> (Vec<Line<'static>>, u16) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut visual_y: u16 = 0;

    if let Some(root) = thread.root_post() {
        let mut root_lines = Vec::new();
        append_post_lines(
            &mut root_lines,
            root,
            PostRenderOptions {
                grouped: false,
                selected: false,
                max_width: width,
                show_reply_badge: false,
            },
            state,
        );
        for line in root_lines {
            push_wrapped_line(&mut lines, &mut visual_y, width, line);
        }
    }

    push_wrapped_line(&mut lines, &mut visual_y, width, Line::raw(""));
    push_thread_replies(state, thread, width, &mut lines, &mut visual_y);
    push_wrapped_line(&mut lines, &mut visual_y, width, Line::raw(""));
    (lines, visual_y)
}

fn push_thread_replies(
    state: &AppState,
    thread: &ThreadState,
    width: u16,
    lines: &mut Vec<Line<'static>>,
    visual_y: &mut u16,
) {
    let replies: Vec<_> = thread
        .posts
        .iter()
        .filter(|post| post.id != thread.root_post_id)
        .collect();

    if thread.loading && replies.is_empty() {
        push_thread_notice(lines, visual_y, width, true, state);
        return;
    }
    if replies.is_empty() {
        push_thread_notice(lines, visual_y, width, false, state);
        return;
    }

    let label = format_replies_label(replies.len());
    push_wrapped_line(lines, visual_y, width, thread_divider(&label, width, state));
    let mut last_author: Option<(Uuid, u64)> = None;
    for reply in replies {
        let same_group = !reply.is_system()
            && last_author.is_some_and(|(uid, ts)| {
                uid == reply.user_id && reply.create_at.saturating_sub(ts) <= AUTHOR_GROUP_WINDOW_MS
            });
        if !same_group {
            push_wrapped_line(lines, visual_y, width, Line::raw(""));
        }
        let mut reply_lines = Vec::new();
        let opts = PostRenderOptions {
            grouped: same_group,
            selected: false,
            max_width: width,
            show_reply_badge: false,
        };
        append_post_lines(&mut reply_lines, reply, opts, state);
        for line in reply_lines {
            push_wrapped_line(lines, visual_y, width, line);
        }
        last_author = (!reply.is_system()).then_some((reply.user_id, reply.create_at));
    }
}

fn push_thread_notice(
    lines: &mut Vec<Line<'static>>,
    visual_y: &mut u16,
    width: u16,
    loading: bool,
    state: &AppState,
) {
    let line = if loading {
        let spin = spinner_glyph(state.spinner_frame);
        Line::from(vec![
            Span::styled(
                format!("  {spin} "),
                Style::default().fg(state.theme.accent),
            ),
            Span::styled(
                t!("thread.loading").into_owned(),
                Style::default().fg(state.theme.text_muted),
            ),
        ])
    } else {
        Line::from(Span::styled(
            format!("  {}", t!("thread.empty")),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::DIM),
        ))
    };
    push_wrapped_line(lines, visual_y, width, line);
}

fn push_wrapped_line(
    lines: &mut Vec<Line<'static>>,
    visual_y: &mut u16,
    width: u16,
    line: Line<'static>,
) {
    let h = if width == 0 {
        1
    } else {
        u16::try_from(
            Paragraph::new(line.clone())
                .wrap(Wrap { trim: false })
                .line_count(width),
        )
        .unwrap_or(1)
        .max(1)
    };
    *visual_y = visual_y.saturating_add(h);
    lines.push(line);
}

fn format_replies_label(count: usize) -> String {
    if count == 1 {
        t!("thread.replies_one").into_owned()
    } else {
        t!("thread.replies_many", count = count).into_owned()
    }
}

fn thread_divider(label: &str, width: u16, state: &AppState) -> Line<'static> {
    let usable = usize::from(width.saturating_sub(4));
    let text = format!(" {label} ");
    let side = usable.saturating_sub(Span::raw(&text).width()) / 2;
    let bar = "─".repeat(side.min(14));
    Line::from(Span::styled(
        format!("  {bar}{text}{bar}"),
        Style::default().fg(state.theme.text_muted),
    ))
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, thread: &ThreadState) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(2), Constraint::Min(10)])
        .split(area);
    frame.render_widget(&thread.composer, cols[1]);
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
