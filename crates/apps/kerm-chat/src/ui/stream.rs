//! Shared cached stream rendering, viewport windowing, and line-builder helpers
//! used by both the main channel message stream and the thread reply panel.

use std::cell::RefCell;

use kerm_chat_api::models::post::Post;
use kerm_tui::{HyperlinkRegion, Theme};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use uuid::Uuid;

use super::{
    linked_markdown::{RenderedLines, collect_visible_hyperlinks},
    message_item::{PostRenderOptions, append_post_lines, post_is_bot},
};
use crate::state::{AppState, LineLink, MessageStreamState, PostSpan};

/// Maximum gap (5 minutes) to group consecutive messages from the same author under one header.
const AUTHOR_GROUP_WINDOW_MS: u64 = 5 * 60 * 1_000;

/// Viewport parameters for [`render_cached_stream`].
#[derive(Clone, Copy)]
pub(super) struct StreamViewport {
    pub(super) area: Rect,
    pub(super) focused: bool,
    pub(super) force_refresh: bool,
    pub(super) osc8_hyperlinks: bool,
}

/// Output produced by [`StreamBuilder`] for [`MessageRenderCache`].
pub(super) struct BuiltStream {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) line_links: Vec<Vec<LineLink>>,
    pub(super) heights: Vec<u16>,
    pub(super) spans: Vec<PostSpan>,
}

/// Visible logical-line slice covering a wrapped-row window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LineWindow {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) intra: u16,
}

/// Incremental builder that tracks wrapped visual heights, clickable links, and post spans.
pub(super) struct StreamBuilder {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) line_links: Vec<Vec<LineLink>>,
    pub(super) heights: Vec<u16>,
    pub(super) spans: Vec<PostSpan>,
    pub(super) visual_y: u16,
    pub(super) width: u16,
    next_link_id: u64,
}

impl StreamBuilder {
    pub(super) const fn new(width: u16) -> Self {
        Self::with_link_id_base(width, 0)
    }

    pub(super) const fn with_link_id_base(width: u16, link_id_base: u64) -> Self {
        Self {
            lines: Vec::new(),
            line_links: Vec::new(),
            heights: Vec::new(),
            spans: Vec::new(),
            visual_y: 0,
            width,
            next_link_id: link_id_base,
        }
    }

    pub(super) fn push(&mut self, line: Line<'static>) {
        self.push_with_links(line, Vec::new());
    }

    fn push_with_links(&mut self, line: Line<'static>, links: Vec<LineLink>) {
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
        self.line_links.push(links);
    }

    pub(super) fn push_post(&mut self, post: &Post, opts: PostRenderOptions, state: &AppState) {
        let start_line = self.visual_y;
        let mut rendered = RenderedLines::with_next_link_id(self.next_link_id);
        append_post_lines(&mut rendered, post, opts, state);
        self.next_link_id = rendered.next_link_id();
        for (line, links) in rendered.lines.into_iter().zip(rendered.links) {
            self.push_with_links(line, links);
        }
        if !post.is_system() {
            self.spans.push(PostSpan {
                post_id: post.id,
                start_line,
                end_line: self.visual_y,
            });
        }
    }

    pub(super) fn finish(self) -> BuiltStream {
        BuiltStream {
            lines: self.lines,
            line_links: self.line_links,
            heights: self.heights,
            spans: self.spans,
        }
    }
}

/// Refreshes `stream`'s render cache when dirty, renders the visible wrapped-line viewport into
/// `viewport.area`, projects visible OSC 8 hyperlink regions, updates `stream.last_max_scroll`,
/// and returns the computed `top_line`.
pub(super) fn render_cached_stream(
    frame: &mut Frame<'_>,
    stream: &MessageStreamState,
    viewport: StreamViewport,
    hyperlink_out: Option<&RefCell<Vec<HyperlinkRegion>>>,
    build: impl FnOnce(u16) -> BuiltStream,
) -> u16 {
    refresh_stream_cache(stream, viewport, build);
    {
        let cache = stream.render_cache.borrow();
        let max_scroll = cache.total_lines.saturating_sub(viewport.area.height);
        stream.last_max_scroll.set(max_scroll);
    }
    stream.apply_pending_anchor();
    stream.apply_pending_scroll_to_selected(viewport.area.height);

    let cache = stream.render_cache.borrow();
    let max_scroll = stream.last_max_scroll.get();
    let clamped_offset = stream.scroll_from_bottom.get().min(max_scroll);
    let top_line = max_scroll.saturating_sub(clamped_offset);

    frame.render_widget(Clear, viewport.area);
    let window = visible_line_window(&cache.line_offsets, top_line, viewport.area.height);
    let slice = cache
        .lines
        .get(window.start..window.end)
        .unwrap_or_default();
    let borrowed = borrow_lines(slice);
    let wrapped = Paragraph::new(borrowed)
        .wrap(Wrap { trim: false })
        .scroll((window.intra, 0));
    frame.render_widget(wrapped, viewport.area);
    if viewport.osc8_hyperlinks
        && let Some(regions_cell) = hyperlink_out
    {
        collect_visible_hyperlinks(
            &cache,
            window,
            top_line,
            viewport.area,
            &mut regions_cell.borrow_mut(),
        );
    }
    top_line
}

fn refresh_stream_cache(
    stream: &MessageStreamState,
    viewport: StreamViewport,
    build: impl FnOnce(u16) -> BuiltStream,
) {
    let mut cache = stream.render_cache.borrow_mut();
    let width = viewport.area.width;
    let dirty = cache.revision != stream.posts_revision
        || cache.width != width
        || cache.selected_post_id != stream.selected_post_id
        || cache.messages_focused != viewport.focused
        || cache.osc8_hyperlinks != viewport.osc8_hyperlinks
        || viewport.force_refresh;
    if dirty {
        let rendered = build(width);
        let line_offsets = cumulative_line_offsets(&rendered.heights);
        let total_lines =
            u16::try_from(line_offsets.last().copied().unwrap_or(0)).unwrap_or(u16::MAX);
        cache.lines = rendered.lines;
        cache.line_links = rendered.line_links;
        cache.total_lines = total_lines;
        cache.line_offsets = line_offsets;
        cache.post_spans = rendered.spans;
        cache.revision = stream.posts_revision;
        cache.width = width;
        cache.selected_post_id = stream.selected_post_id;
        cache.messages_focused = viewport.focused;
        cache.osc8_hyperlinks = viewport.osc8_hyperlinks;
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

/// Identity + timestamp of the previous rendered post used for 5-minute author grouping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthorGroupKey {
    user_id: Uuid,
    author_override: Option<String>,
    is_bot: bool,
    create_at: u64,
}

impl AuthorGroupKey {
    /// Builds a grouping key for `post`, returning `None` for system notices.
    pub(super) fn from_post(post: &Post, state: &AppState) -> Option<Self> {
        (!post.is_system()).then(|| {
            let is_bot = post_is_bot(post, state);
            Self {
                user_id: post.user_id,
                author_override: is_bot
                    .then(|| post.author_override())
                    .flatten()
                    .map(str::to_owned),
                is_bot,
                create_at: post.create_at,
            }
        })
    }
}

/// Returns `true` if `post` should be visually grouped under `last_author`'s header.
pub(super) fn is_same_author_group(
    post: &Post,
    last_author: Option<&AuthorGroupKey>,
    state: &AppState,
) -> bool {
    !post.is_system()
        && last_author.is_some_and(|prev| {
            let is_bot = post_is_bot(post, state);
            let author_override = is_bot.then(|| post.author_override()).flatten();
            prev.user_id == post.user_id
                && prev.author_override.as_deref() == author_override
                && prev.is_bot == is_bot
                && post.create_at.saturating_sub(prev.create_at) <= AUTHOR_GROUP_WINDOW_MS
        })
}

/// Renders a centered horizontal divider line with `label` flanked by `─` bars up to `max_bar`.
pub(super) fn centered_divider(
    label: &str,
    width: u16,
    max_bar: usize,
    theme: &Theme,
) -> Line<'static> {
    centered_divider_styled(label, width, max_bar, Style::default().fg(theme.text_muted))
}

/// Renders a centered horizontal divider line with a custom [`Style`].
pub(super) fn centered_divider_styled(
    label: &str,
    width: u16,
    max_bar: usize,
    style: Style,
) -> Line<'static> {
    let usable = usize::from(width.saturating_sub(4));
    let text = format!(" {label} ");
    let side = usable.saturating_sub(Span::raw(&text).width()) / 2;
    let bar = "─".repeat(side.min(max_bar));
    Line::from(Span::styled(format!("  {bar}{text}{bar}"), style))
}
