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
    render_attachments_line, render_horizontal_divider,
    sidebar::truncate_to_width,
    spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane, PaginationState, PostSpan, ThreadState},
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
    let composer_height = composer_lines.saturating_add(2);
    let is_editing = state.editing_post.is_some_and(|e| e.in_thread);

    // Fixed 1-line transient slot mirrors the main chat column so both composer dividers stay
    // horizontally aligned across the split and entering edit mode never shifts the stream.
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),               // thread header + rule
            Constraint::Min(4),                  // root post + reply stream
            Constraint::Length(1),               // fixed transient slot (editing indicator)
            Constraint::Length(1),               // focus rule above thread composer
            Constraint::Length(composer_height), // dedicated thread reply composer
        ])
        .split(area);

    record_thread_regions(state, area, sections[1], sections[4]);
    render_header(frame, sections[0], state, thread, is_narrow);
    render_stream(frame, sections[1], state, thread);
    if is_editing {
        render_thread_editing_line(frame, sections[2], state);
    } else if !thread.pending_attachments.is_empty() {
        render_attachments_line(
            frame,
            sections[2],
            &thread.pending_attachments,
            &state.theme,
        );
    }

    let composer_focused = state.focus == FocusPane::ThreadComposer;
    render_horizontal_divider(frame, sections[3], &state.theme, composer_focused);
    render_composer(frame, sections[4], state, thread, composer_focused);
}

fn render_thread_editing_line(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = Line::from(vec![
        Span::styled(
            "  ✎ ",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            t!("messages.editing_banner").into_owned(),
            Style::default().fg(state.theme.accent_secondary),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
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
    let scroll_badge = (thread.stream.scroll_from_bottom > 0).then(|| {
        t!(
            "messages.scroll_badge",
            lines = thread.stream.scroll_from_bottom
        )
        .into_owned()
    });
    let right_text = scroll_badge
        .as_deref()
        .map_or_else(|| hint.clone(), |badge| format!("{badge}  {hint}"));
    let title = build_header_title(state, thread, is_narrow);
    let right_w = Span::raw(&right_text).width();
    let max_left = usize::from(rows[0].width).saturating_sub(right_w + 4);
    let trimmed_left = truncate_to_width(&title, max_left);
    let left_w = Span::raw(&trimmed_left).width();
    let pad = usize::from(rows[0].width).saturating_sub(left_w + right_w + 3);

    let mut header_spans = vec![
        Span::styled(
            format!("  {trimmed_left}"),
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
    ];
    if let Some(badge) = scroll_badge {
        header_spans.push(Span::styled(
            format!("{badge}  "),
            Style::default()
                .fg(state.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
    }
    record_thread_close_btn(state, rows[0], &hint);
    header_spans.push(Span::styled(
        hint,
        Style::default().fg(state.theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(Line::from(header_spans)), rows[0]);

    let stream_focused = state.focus == FocusPane::ThreadMessages;
    render_horizontal_divider(frame, rows[1], &state.theme, stream_focused);
}

fn record_thread_close_btn(state: &AppState, header_row: Rect, hint: &str) {
    let hint_w = u16::try_from(Span::raw(hint).width()).unwrap_or(0);
    let close_x = header_row.right().saturating_sub(hint_w.saturating_add(1));
    let mut regions = state.layout.get();
    regions.thread_close_btn = Rect::new(close_x, header_row.y, hint_w, 1);
    state.layout.set(regions);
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
    let cache = thread.stream.render_cache.borrow();
    let max_scroll = cache.total_lines.saturating_sub(area.height);
    thread.stream.last_max_scroll.set(max_scroll);

    let clamped_offset = thread.stream.scroll_from_bottom.min(max_scroll);
    let top_line = max_scroll.saturating_sub(clamped_offset);

    let mut regions = state.layout.get();
    regions.thread_stream_top_line = top_line;
    state.layout.set(regions);

    frame.render_widget(Clear, area);
    let borrowed = borrow_lines(&cache.lines);
    let wrapped = Paragraph::new(borrowed)
        .wrap(Wrap { trim: false })
        .scroll((top_line, 0));
    frame.render_widget(wrapped, area);
}

fn refresh_thread_cache(state: &AppState, thread: &ThreadState, width: u16) {
    let mut cache = thread.stream.render_cache.borrow_mut();
    let focused = state.focus == FocusPane::ThreadMessages;
    let dirty = cache.revision != thread.stream.posts_revision
        || cache.width != width
        || cache.selected_post_id != thread.stream.selected_post_id
        || cache.messages_focused != focused
        || thread.loading;
    if dirty {
        let (lines, spans, total_lines) = build_thread_lines(state, thread, width, focused);
        cache.lines = lines;
        cache.post_spans = spans;
        cache.total_lines = total_lines;
        cache.revision = thread.stream.posts_revision;
        cache.width = width;
        cache.selected_post_id = thread.stream.selected_post_id;
        cache.messages_focused = focused;
    }
}

struct ThreadStreamBuilder {
    lines: Vec<Line<'static>>,
    spans: Vec<PostSpan>,
    visual_y: u16,
    width: u16,
}

impl ThreadStreamBuilder {
    const fn new(width: u16) -> Self {
        Self {
            lines: Vec::new(),
            spans: Vec::new(),
            visual_y: 0,
            width,
        }
    }

    fn push(&mut self, line: Line<'static>) {
        let h = if self.width == 0 {
            1
        } else {
            u16::try_from(
                Paragraph::new(line.clone())
                    .wrap(Wrap { trim: false })
                    .line_count(self.width),
            )
            .unwrap_or(1)
            .max(1)
        };
        self.visual_y = self.visual_y.saturating_add(h);
        self.lines.push(line);
    }

    fn push_post(
        &mut self,
        post: &kerm_chat_api::models::post::Post,
        grouped: bool,
        selected: bool,
        state: &AppState,
    ) {
        let start_line = self.visual_y;
        let mut post_lines = Vec::new();
        let opts = PostRenderOptions {
            grouped,
            selected,
            max_width: self.width,
            show_reply_badge: false,
        };
        append_post_lines(&mut post_lines, post, opts, state);
        for line in post_lines {
            self.push(line);
        }
        if !post.is_system() {
            self.spans.push(PostSpan {
                post_id: post.id,
                start_line,
                end_line: self.visual_y,
            });
        }
    }
}

fn build_thread_lines(
    state: &AppState,
    thread: &ThreadState,
    width: u16,
    show_selection: bool,
) -> (Vec<Line<'static>>, Vec<PostSpan>, u16) {
    let mut builder = ThreadStreamBuilder::new(width);

    if let Some(root) = thread.root_post() {
        let selected = show_selection && thread.stream.selected_post_id == Some(root.id);
        builder.push_post(root, false, selected, state);
    }

    builder.push(Line::raw(""));
    push_thread_replies(&mut builder, state, thread, show_selection);
    builder.push(Line::raw(""));
    (builder.lines, builder.spans, builder.visual_y)
}

fn push_thread_replies(
    builder: &mut ThreadStreamBuilder,
    state: &AppState,
    thread: &ThreadState,
    show_selection: bool,
) {
    let replies: Vec<_> = thread
        .stream
        .posts
        .iter()
        .filter(|post| post.id != thread.root_post_id)
        .collect();

    if thread.loading && replies.is_empty() {
        push_thread_notice(builder, true, state);
        return;
    }
    if replies.is_empty() {
        push_thread_notice(builder, false, state);
        return;
    }

    let label = format_replies_label(replies.len());
    builder.push(thread_divider(&label, builder.width, state));
    if thread.pagination == PaginationState::Loading {
        builder.push(thread_divider(
            &t!("messages.loading_older"),
            builder.width,
            state,
        ));
    }
    let mut last_author: Option<(Uuid, u64)> = None;
    for reply in replies {
        let same_group = !reply.is_system()
            && last_author.is_some_and(|(uid, ts)| {
                uid == reply.user_id && reply.create_at.saturating_sub(ts) <= AUTHOR_GROUP_WINDOW_MS
            });
        if !same_group {
            builder.push(Line::raw(""));
        }
        let selected = show_selection && thread.stream.selected_post_id == Some(reply.id);
        builder.push_post(reply, same_group, selected, state);
        last_author = (!reply.is_system()).then_some((reply.user_id, reply.create_at));
    }
}

fn push_thread_notice(builder: &mut ThreadStreamBuilder, loading: bool, state: &AppState) {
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
    builder.push(line);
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

fn render_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    focused: bool,
) {
    let inner = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(2).max(1),
    );
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(inner);
    let prompt_color = if focused {
        state.theme.accent
    } else {
        state.theme.text_muted
    };
    let prompt = Line::from(Span::styled(
        "  ❯ ",
        Style::default()
            .fg(prompt_color)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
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
