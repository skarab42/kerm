//! Modern Charm-style author-grouped message stream with `tui-markdown`, emojis, and selection.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;
use uuid::Uuid;

use super::message_item::{PostRenderOptions, append_post_lines};
use crate::{
    format::format_date,
    state::{AppState, FocusPane, LoadStatus, PaginationState, PostSpan},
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

    let mut regions = state.layout.get();
    regions.messages_stream = area;
    regions.stream_top_line = top_line;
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

fn refresh_stream_cache(state: &AppState, width: u16) {
    let mut cache = state.render_cache.borrow_mut();
    let messages_focused = state.focus == FocusPane::Messages;
    let dirty = cache.revision != state.posts_revision
        || cache.width != width
        || cache.selected_post_id != state.selected_post_id
        || cache.messages_focused != messages_focused;
    if dirty {
        let (lines, heights, post_spans) = build_stream_lines(state, width);
        let line_offsets = cumulative_line_offsets(&heights);
        let total_lines =
            u16::try_from(line_offsets.last().copied().unwrap_or(0)).unwrap_or(u16::MAX);
        cache.lines = lines;
        cache.total_lines = total_lines;
        cache.line_offsets = line_offsets;
        cache.post_spans = post_spans;
        cache.revision = state.posts_revision;
        cache.width = width;
        cache.selected_post_id = state.selected_post_id;
        cache.messages_focused = messages_focused;
    }
}

pub(super) fn borrow_lines<'a>(lines: &'a [Line<'static>]) -> Vec<Line<'a>> {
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

pub(super) struct StreamBuilder {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) heights: Vec<u16>,
    pub(super) spans: Vec<PostSpan>,
    pub(super) visual_y: u16,
    pub(super) width: u16,
}

impl StreamBuilder {
    pub(super) const fn new(width: u16) -> Self {
        Self {
            lines: Vec::new(),
            heights: Vec::new(),
            spans: Vec::new(),
            visual_y: 0,
            width,
        }
    }

    pub(super) fn push(&mut self, line: Line<'static>) {
        let wrapped_h = if self.width == 0 {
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
        self.visual_y = self.visual_y.saturating_add(wrapped_h);
        self.heights.push(wrapped_h);
        self.lines.push(line);
    }
}

/// Visible logical-line slice covering a wrapped-row window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LineWindow {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) intra: u16,
}

/// Builds cumulative wrapped-row offsets (`offsets[i]` = wrapped rows before logical line `i`).
pub(super) fn cumulative_line_offsets(heights: &[u16]) -> Vec<u32> {
    let mut offsets = Vec::with_capacity(heights.len() + 1);
    offsets.push(0);
    let mut total = 0_u32;
    for &height in heights {
        total += u32::from(height);
        offsets.push(total);
    }
    offsets
}

/// Slices the cached logical lines covering wrapped rows `top_line..top_line + height` so each
/// frame wraps only viewport lines instead of re-wrapping the whole stream above the scroll.
pub(super) fn visible_line_window(line_offsets: &[u32], top_line: u16, height: u16) -> LineWindow {
    if line_offsets.len() < 2 || height == 0 {
        return LineWindow {
            start: 0,
            end: 0,
            intra: 0,
        };
    }
    let top = u32::from(top_line);
    let last_row = top.saturating_add(u32::from(height.saturating_sub(1)));
    let last_index = line_offsets.len() - 1;
    let start = line_offsets
        .partition_point(|&offset| offset <= top)
        .saturating_sub(1)
        .min(last_index);
    let end = line_offsets
        .partition_point(|&offset| offset <= last_row)
        .min(last_index)
        .clamp(start, last_index);
    let base = line_offsets.get(start).copied().unwrap_or(0);
    let intra = u16::try_from(top.saturating_sub(base)).unwrap_or(0);
    LineWindow { start, end, intra }
}

fn build_stream_lines(
    state: &AppState,
    width: u16,
) -> (Vec<Line<'static>>, Vec<u16>, Vec<PostSpan>) {
    let mut builder = StreamBuilder::new(width);
    push_top_divider(&mut builder, state);

    let mut current_day = String::new();
    let mut last_author: Option<(Uuid, u64)> = None;
    let show_selection = state.focus == FocusPane::Messages;

    for post in &state.posts {
        let day = format_date(post.create_at);
        if day != current_day {
            if !builder.lines.is_empty() {
                builder.push(Line::raw(""));
            }
            builder.push(centered_divider(&day, width, state));
            current_day = day;
            last_author = None;
        }

        let same_group = is_same_author_group(post, last_author);
        let selected = show_selection && state.selected_post_id == Some(post.id);
        push_post_block(&mut builder, post, same_group, selected, state);
        last_author = (!post.is_system()).then_some((post.user_id, post.create_at));
    }

    builder.push(Line::raw(""));
    (builder.lines, builder.heights, builder.spans)
}

fn push_top_divider(builder: &mut StreamBuilder, state: &AppState) {
    if state.pagination == PaginationState::Loading {
        builder.push(centered_divider(
            &t!("messages.loading_older"),
            builder.width,
            state,
        ));
    } else if state.pagination == PaginationState::Exhausted && state.has_limitation {
        builder.push(centered_divider(
            &t!("messages.plan_limit"),
            builder.width,
            state,
        ));
    }
}

pub(super) fn is_same_author_group(
    post: &kerm_chat_api::models::post::Post,
    last_author: Option<(Uuid, u64)>,
) -> bool {
    !post.is_system()
        && last_author.is_some_and(|(prev_user, prev_ts)| {
            prev_user == post.user_id
                && post.create_at.saturating_sub(prev_ts) <= AUTHOR_GROUP_WINDOW_MS
        })
}

fn push_post_block(
    builder: &mut StreamBuilder,
    post: &kerm_chat_api::models::post::Post,
    same_group: bool,
    selected: bool,
    state: &AppState,
) {
    if !same_group && !builder.lines.is_empty() {
        builder.push(Line::raw(""));
    }
    let start_line = builder.visual_y;
    let mut post_lines = Vec::new();
    append_post_lines(
        &mut post_lines,
        post,
        PostRenderOptions {
            grouped: same_group,
            selected,
            max_width: builder.width,
            show_reply_badge: true,
        },
        state,
    );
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
