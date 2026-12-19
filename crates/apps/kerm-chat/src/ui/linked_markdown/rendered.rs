//! Per-post rendered line accumulator and Markdown cache session for [`super`].

use std::collections::VecDeque;

use ratatui::text::Line;

use super::wide::RenderedScrollbar;
use crate::state::{
    LineLink,
    render_cache::{CachedMarkdownEntry, CachedPostMarkdown},
};

#[derive(Debug, Default)]
struct PostMarkdownSession {
    prev: VecDeque<CachedMarkdownEntry>,
    next: VecDeque<CachedMarkdownEntry>,
    #[cfg(test)]
    parses: usize,
}

/// Accumulator of rendered stream lines paired with per-line clickable hyperlink metadata
/// and a monotonic link ID counter.
#[derive(Debug, Default)]
pub(in crate::ui) struct RenderedLines {
    pub(in crate::ui) lines: Vec<Line<'static>>,
    pub(in crate::ui) links: Vec<Vec<LineLink>>,
    pub(in crate::ui) max_scroll_x: u16,
    pub(in crate::ui) scrollbars: Vec<RenderedScrollbar>,
    next_link_id: u64,
    post_cache: Option<PostMarkdownSession>,
}

impl RenderedLines {
    pub(in crate::ui) const fn with_next_link_id(next_link_id: u64) -> Self {
        Self {
            lines: Vec::new(),
            links: Vec::new(),
            max_scroll_x: 0,
            scrollbars: Vec::new(),
            next_link_id,
            post_cache: None,
        }
    }

    pub(in crate::ui) fn with_post_cache(next_link_id: u64, prev: CachedPostMarkdown) -> Self {
        Self {
            post_cache: Some(PostMarkdownSession {
                prev: prev.entries,
                next: VecDeque::new(),
                #[cfg(test)]
                parses: 0,
            }),
            ..Self::with_next_link_id(next_link_id)
        }
    }

    pub(in crate::ui) fn take_post_cache(&mut self) -> CachedPostMarkdown {
        self.post_cache
            .take()
            .map_or_default(|session| CachedPostMarkdown {
                entries: session.next,
            })
    }

    #[cfg(test)]
    pub(in crate::ui) fn post_cache_parses(&self) -> usize {
        self.post_cache.as_ref().map_or(0, |s| s.parses)
    }

    pub(super) const fn has_post_cache(&self) -> bool {
        self.post_cache.is_some()
    }

    pub(super) fn take_matching_entry(
        &mut self,
        matches: impl FnOnce(&CachedMarkdownEntry) -> bool,
    ) -> Option<CachedMarkdownEntry> {
        let session = self.post_cache.as_mut()?;
        let entry = session.prev.pop_front()?;
        matches(&entry).then_some(entry)
    }

    pub(super) fn store_cache_entry(&mut self, entry: CachedMarkdownEntry) {
        if let Some(session) = self.post_cache.as_mut() {
            session.next.push_back(entry);
        }
    }

    pub(super) fn record_and_store_cache_entry(&mut self, entry: CachedMarkdownEntry) {
        if let Some(session) = self.post_cache.as_mut() {
            #[cfg(test)]
            {
                session.parses += 1;
            }
            session.next.push_back(entry);
        }
    }

    pub(in crate::ui) const fn next_link_id(&self) -> u64 {
        self.next_link_id
    }

    pub(in crate::ui) fn push(&mut self, line: Line<'static>) {
        self.lines.push(line);
        self.links.push(Vec::new());
    }

    pub(super) fn push_linked(&mut self, line: Line<'static>, links: Vec<LineLink>) {
        self.lines.push(line);
        self.links.push(links);
    }

    pub(super) const fn alloc_link_id(&mut self) -> u64 {
        self.next_link_id = self.next_link_id.wrapping_add(1);
        self.next_link_id
    }
}
