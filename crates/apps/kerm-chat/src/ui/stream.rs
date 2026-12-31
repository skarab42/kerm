//! Shared cached stream rendering, viewport windowing, and line-builder helpers
//! used by both the main channel message stream and the thread reply panel.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use kerm_chat_api::models::post::Post;
use kerm_tui::{HyperlinkRegion, Theme, clear_surface_rect};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use uuid::Uuid;

use super::{
    linked_markdown::{RenderedLines, collect_visible_hyperlinks},
    message_item::{PostRenderOptions, append_post_lines},
};
use crate::state::{
    AppState, InlineScrollbarHit, LineLink, MessageStreamState, PostMarkdownCache, PostSpan,
};

/// Viewport parameters for [`render_cached_stream`].
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-viewport rendering flags for cached stream invalidation"
)]
pub(super) struct StreamViewport {
    pub(super) area: Rect,
    pub(super) focused: bool,
    pub(super) force_refresh: bool,
    pub(super) osc8_hyperlinks: bool,
    pub(super) code_line_numbers: bool,
    pub(super) theme: Theme,
    pub(super) surface_bg: Option<Color>,
}

/// Output produced by [`StreamBuilder`] for [`MessageRenderCache`].
pub(super) struct BuiltStream {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) line_links: Vec<Vec<LineLink>>,
    pub(super) heights: Vec<u16>,
    pub(super) spans: Vec<PostSpan>,
    pub(super) post_max_scroll_x: HashMap<Uuid, u16>,
    pub(super) scrollbar_hits: Vec<InlineScrollbarHit>,
    pub(super) seen_post_ids: HashSet<Uuid>,
}

/// Visible logical-line slice covering a wrapped-row window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LineWindow {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) intra: u16,
}

/// Stream height threshold below which inline image thumbnails use the compact 5-row cap.
const COMPACT_VIEWPORT_HEIGHT_THRESHOLD: u16 = 26;

/// Incremental builder that tracks wrapped visual heights, clickable links, and post spans.
pub(super) struct StreamBuilder<'a> {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) line_links: Vec<Vec<LineLink>>,
    pub(super) heights: Vec<u16>,
    pub(super) spans: Vec<PostSpan>,
    pub(super) post_max_scroll_x: HashMap<Uuid, u16>,
    pub(super) scrollbar_hits: Vec<InlineScrollbarHit>,
    seen_post_ids: HashSet<Uuid>,
    post_cache: &'a mut PostMarkdownCache,
    pub(super) visual_y: u16,
    pub(super) width: u16,
    pub(super) compact_viewport: bool,
    next_link_id: u64,
}

impl<'a> StreamBuilder<'a> {
    pub(super) fn new(
        width: u16,
        compact_viewport: bool,
        post_cache: &'a mut PostMarkdownCache,
    ) -> Self {
        Self::with_link_id_base(width, compact_viewport, 0, post_cache)
    }

    pub(super) fn with_link_id_base(
        width: u16,
        compact_viewport: bool,
        link_id_base: u64,
        post_cache: &'a mut PostMarkdownCache,
    ) -> Self {
        Self {
            lines: Vec::new(),
            line_links: Vec::new(),
            heights: Vec::new(),
            spans: Vec::new(),
            post_max_scroll_x: HashMap::new(),
            scrollbar_hits: Vec::new(),
            seen_post_ids: HashSet::new(),
            post_cache,
            visual_y: 0,
            width,
            compact_viewport,
            next_link_id: link_id_base,
        }
    }

    pub(super) fn push(&mut self, line: Line<'static>) {
        self.push_with_links(line, Vec::new());
    }

    fn push_with_links(&mut self, line: Line<'static>, links: Vec<LineLink>) {
        let wrapped_h = if self.width == 0
            || (line.width() <= usize::from(self.width)
                && line.spans.iter().all(|s| !s.content.contains('\n')))
        {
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
        let mut rendered = if post.is_system() {
            RenderedLines::with_next_link_id(self.next_link_id)
        } else {
            let prev = self.post_cache.take_post(post.id);
            RenderedLines::with_post_cache(self.next_link_id, prev)
        };
        append_post_lines(&mut rendered, post, opts, state);
        self.next_link_id = rendered.next_link_id();
        if !post.is_system() {
            #[cfg(test)]
            self.post_cache.record_parses(rendered.post_cache_parses());
            let next_cache = rendered.take_post_cache();
            self.post_cache.store_post(post.id, next_cache);
            self.seen_post_ids.insert(post.id);
        }

        let mut line_visual_rows = Vec::with_capacity(rendered.lines.len());
        for (line, links) in rendered.lines.into_iter().zip(rendered.links) {
            line_visual_rows.push(self.visual_y);
            self.push_with_links(line, links);
        }
        if !post.is_system() {
            if rendered.max_scroll_x > 0 {
                self.post_max_scroll_x
                    .insert(post.id, rendered.max_scroll_x);
            }
            for bar in rendered.scrollbars {
                if let Some(&visual_line) = line_visual_rows.get(bar.line_idx) {
                    self.scrollbar_hits.push(InlineScrollbarHit {
                        post_id: post.id,
                        visual_line,
                        start_col: bar.start_col,
                        width: bar.width,
                        max_scroll_x: bar.max_scroll_x,
                    });
                }
            }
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
            post_max_scroll_x: self.post_max_scroll_x,
            scrollbar_hits: self.scrollbar_hits,
            seen_post_ids: self.seen_post_ids,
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
    build: impl FnOnce(u16, bool, &mut PostMarkdownCache) -> BuiltStream,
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

    clear_surface_rect(frame, viewport.area, viewport.surface_bg);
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
    build: impl FnOnce(u16, bool, &mut PostMarkdownCache) -> BuiltStream,
) {
    let mut cache = stream.render_cache.borrow_mut();
    let width = viewport.area.width;
    let compact_viewport = viewport.area.height < COMPACT_VIEWPORT_HEIGHT_THRESHOLD;
    let dirty = viewport.force_refresh
        || cache.is_stale(
            (
                stream.posts_revision,
                stream.selected_post_id,
                width,
                compact_viewport,
            ),
            (
                viewport.focused,
                viewport.osc8_hyperlinks,
                viewport.code_line_numbers,
            ),
            viewport.theme,
        );
    if !dirty {
        return;
    }
    #[cfg(test)]
    {
        cache.rebuild_count += 1;
    }
    cache.post_markdown.prepare(
        width,
        viewport.theme,
        viewport.osc8_hyperlinks,
        viewport.code_line_numbers,
    );
    let rendered = build(width, compact_viewport, &mut cache.post_markdown);
    cache.post_markdown.retain_posts(&rendered.seen_post_ids);
    let line_offsets = cumulative_line_offsets(&rendered.heights);
    let total_lines = u16::try_from(line_offsets.last().copied().unwrap_or(0)).unwrap_or(u16::MAX);
    cache.lines = rendered.lines;
    cache.line_links = rendered.line_links;
    cache.total_lines = total_lines;
    cache.line_offsets = line_offsets;
    cache.post_spans = rendered.spans;
    cache.post_max_scroll_x = rendered.post_max_scroll_x;
    cache.scrollbar_hits = rendered.scrollbar_hits;
    cache.revision = stream.posts_revision;
    cache.width = width;
    cache.compact_viewport = compact_viewport;
    cache.selected_post_id = stream.selected_post_id;
    cache.messages_focused = viewport.focused;
    cache.osc8_hyperlinks = viewport.osc8_hyperlinks;
    cache.code_line_numbers = viewport.code_line_numbers;
    cache.theme = Some(viewport.theme);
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
