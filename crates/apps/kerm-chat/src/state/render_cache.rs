//! Cached rendered message stream lines and per-post parsed Markdown blocks.

use std::collections::{HashMap, HashSet, VecDeque};

use kerm_tui::{LinkedSpan, Theme, WrappedLinkedRow};
use ratatui::text::{Line, Span};
use uuid::Uuid;

use super::types::{InlineScrollbarHit, LineLink, PostSpan};

/// Pre-wrapped or pre-sliced Markdown block cached for a single post body or attachment.
#[derive(Debug, Clone)]
pub(crate) enum CachedMarkdownBlock {
    /// One prose `MarkdownLine` already parsed and wrapped to `max_width`.
    Prose(Vec<WrappedLinkedRow>),
    /// Contiguous non-wrapping block (GFM table or fenced code block), ready for horizontal slicing.
    Wide {
        lines: Vec<Vec<LinkedSpan>>,
        max_line_w: usize,
    },
    /// Trailing grouped-edited suffix line emitted after a trailing wide block.
    SuffixLine(Span<'static>),
}

/// One cached Markdown render call inside a post (body, webhook attachment, or permalink quote).
#[derive(Debug, Clone)]
pub(crate) enum CachedMarkdownEntry {
    /// Uncapped Markdown rendered via `append_linked_markdown`.
    Full {
        source: String,
        max_width: usize,
        suffix: Option<String>,
        blocks: Vec<CachedMarkdownBlock>,
    },
    /// Line-capped Markdown rendered via `append_capped_linked_markdown`.
    Capped {
        source: String,
        max_width: usize,
        max_lines: usize,
        rows: Vec<(usize, WrappedLinkedRow)>,
    },
}

/// Cached Markdown entries for a single post in deterministic render traversal order.
#[derive(Debug, Default, Clone)]
pub(crate) struct CachedPostMarkdown {
    pub(crate) entries: VecDeque<CachedMarkdownEntry>,
}

/// Per-post Markdown + `syntect` + prose-wrap cache owned by [`MessageRenderCache`].
///
/// Keyed by `(width, theme, osc8_hyperlinks)` at the stream level and by `post_id` (plus exact
/// source text, column width, and optional suffix) per post, so selection moves, focus toggles,
/// and horizontal scrolling reuse parsed Markdown bodies without re-running `syntect` or wrapping.
#[derive(Debug, Default)]
pub(crate) struct PostMarkdownCache {
    theme: Option<Theme>,
    width: u16,
    osc8_hyperlinks: bool,
    posts: HashMap<Uuid, CachedPostMarkdown>,
    #[cfg(test)]
    parse_count: usize,
}

impl PostMarkdownCache {
    /// Clears all per-post entries whenever stream-wide rendering parameters change.
    pub(crate) fn prepare(&mut self, width: u16, theme: Theme, osc8_hyperlinks: bool) {
        if self.theme != Some(theme)
            || self.width != width
            || self.osc8_hyperlinks != osc8_hyperlinks
        {
            self.posts.clear();
            self.theme = Some(theme);
            self.width = width;
            self.osc8_hyperlinks = osc8_hyperlinks;
        }
    }

    /// Removes and returns the cached entries for `post_id` (or an empty cache on miss).
    pub(crate) fn take_post(&mut self, post_id: Uuid) -> CachedPostMarkdown {
        self.posts.remove(&post_id).unwrap_or_default()
    }

    /// Stores updated cached entries for `post_id`.
    pub(crate) fn store_post(&mut self, post_id: Uuid, cached: CachedPostMarkdown) {
        if cached.entries.is_empty() {
            self.posts.remove(&post_id);
        } else {
            self.posts.insert(post_id, cached);
        }
    }

    /// Evicts entries for posts no longer present in the stream buffer.
    pub(crate) fn retain_posts(&mut self, active_ids: &HashSet<Uuid>) {
        self.posts.retain(|id, _| active_ids.contains(id));
    }

    #[cfg(test)]
    pub(crate) const fn record_parses(&mut self, count: usize) {
        self.parse_count += count;
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn parse_count(&self) -> usize {
        self.parse_count
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn cached_post_count(&self) -> usize {
        self.posts.len()
    }
}

/// Cached rendered message stream lines keyed by
/// `(posts_revision, width, selection, focus, osc8, theme)`.
#[derive(Debug, Default)]
pub(crate) struct MessageRenderCache {
    pub(crate) revision: u64,
    pub(crate) width: u16,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) messages_focused: bool,
    pub(crate) osc8_hyperlinks: bool,
    pub(crate) theme: Option<Theme>,
    pub(crate) total_lines: u16,
    /// Cumulative wrapped-row offsets (`offsets[i]` = wrapped rows before logical line `i`).
    pub(crate) line_offsets: Vec<u32>,
    pub(crate) post_spans: Vec<PostSpan>,
    /// Maximum horizontal overflow per post (only populated for posts that overflow horizontally).
    pub(crate) post_max_scroll_x: HashMap<Uuid, u16>,
    /// Inline horizontal scrollbar hit targets for mouse click handling.
    pub(crate) scrollbar_hits: Vec<InlineScrollbarHit>,
    pub(crate) lines: Vec<Line<'static>>,
    /// Per-logical-line clickable hyperlink runs parallel to `lines`.
    pub(crate) line_links: Vec<Vec<LineLink>>,
    /// Per-post parsed Markdown + wrapped prose / un-sliced wide-block cache.
    pub(crate) post_markdown: PostMarkdownCache,
}
