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
    composer::{render_attachments_line, render_banner_if_present, render_editing_line},
    message_item::{PostRenderOptions, append_post_lines},
    messages::{
        StreamBuilder, borrow_lines, cumulative_line_offsets, is_same_author_group,
        visible_line_window,
    },
    render_horizontal_divider, spinner_glyph,
    thread_chrome::{format_replies_label, render_composer, render_header},
};
use crate::state::{AppState, FocusPane, PaginationState, PostSpan, ThreadState};

/// Minimum terminal width for rendering the Thread panel side-by-side next to the chat column.
pub(crate) const THREAD_SPLIT_MIN_WIDTH: u16 = 110;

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
        render_editing_line(frame, sections[2], &state.theme);
    } else if !thread.pending_attachments.is_empty() {
        render_attachments_line(
            frame,
            sections[2],
            &thread.pending_attachments,
            &state.theme,
        );
    }

    if is_narrow {
        let overlay_bottom = sections[2].y.saturating_add(sections[2].height);
        render_banner_if_present(frame, sections[1], sections[2], overlay_bottom, state);
    }

    let composer_focused = state.focus == FocusPane::ThreadComposer;
    render_horizontal_divider(frame, sections[3], &state.theme, composer_focused);
    render_composer(frame, sections[4], state, thread, composer_focused);
}

fn record_thread_regions(state: &AppState, area: Rect, stream: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.thread_area = area;
    regions.thread_stream = stream;
    regions.thread_composer = composer;
    state.layout.set(regions);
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
    let window = visible_line_window(&cache.line_offsets, top_line, area.height);
    let slice = cache
        .lines
        .get(window.start..window.end)
        .unwrap_or_default();
    let borrowed = borrow_lines(slice);
    let wrapped = Paragraph::new(borrowed)
        .wrap(Wrap { trim: false })
        .scroll((window.intra, 0));
    frame.render_widget(wrapped, area);
}

fn refresh_thread_cache(state: &AppState, thread: &ThreadState, width: u16) {
    let mut cache = thread.stream.render_cache.borrow_mut();
    let focused = state.focus == FocusPane::ThreadMessages;
    let dirty = cache.revision != thread.stream.posts_revision
        || cache.width != width
        || cache.selected_post_id != thread.stream.selected_post_id
        || cache.messages_focused != focused
        || thread.loading
        || thread.pagination == PaginationState::Loading;
    if dirty {
        let (lines, heights, spans) = build_thread_lines(state, thread, width, focused);
        let line_offsets = cumulative_line_offsets(&heights);
        cache.lines = lines;
        cache.total_lines =
            u16::try_from(line_offsets.last().copied().unwrap_or(0)).unwrap_or(u16::MAX);
        cache.line_offsets = line_offsets;
        cache.post_spans = spans;
        cache.revision = thread.stream.posts_revision;
        cache.width = width;
        cache.selected_post_id = thread.stream.selected_post_id;
        cache.messages_focused = focused;
    }
}

fn push_thread_post(
    builder: &mut StreamBuilder,
    post: &kerm_chat_api::models::post::Post,
    grouped: bool,
    selected: bool,
    state: &AppState,
) {
    let start_line = builder.visual_y;
    let mut post_lines = Vec::new();
    let opts = PostRenderOptions {
        grouped,
        selected,
        max_width: builder.width,
        show_reply_badge: false,
    };
    append_post_lines(&mut post_lines, post, opts, state);
    for line in post_lines {
        builder.push(line);
    }
    if !post.is_system() {
        builder.spans.push(PostSpan {
            post_id: post.id,
            start_line,
            end_line: builder.visual_y,
        });
    }
}

fn build_thread_lines(
    state: &AppState,
    thread: &ThreadState,
    width: u16,
    show_selection: bool,
) -> (Vec<Line<'static>>, Vec<u16>, Vec<PostSpan>) {
    let mut builder = StreamBuilder::new(width);

    if let Some(root) = thread.root_post() {
        let selected = show_selection && thread.stream.selected_post_id == Some(root.id);
        push_thread_post(&mut builder, root, false, selected, state);
    }

    builder.push(Line::raw(""));
    push_thread_replies(&mut builder, state, thread, show_selection);
    builder.push(Line::raw(""));
    (builder.lines, builder.heights, builder.spans)
}

fn push_thread_replies(
    builder: &mut StreamBuilder,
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
        let same_group = is_same_author_group(reply, last_author);
        if !same_group {
            builder.push(Line::raw(""));
        }
        let selected = show_selection && thread.stream.selected_post_id == Some(reply.id);
        push_thread_post(builder, reply, same_group, selected, state);
        last_author = (!reply.is_system()).then_some((reply.user_id, reply.create_at));
    }
}

fn push_thread_notice(builder: &mut StreamBuilder, loading: bool, state: &AppState) {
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
