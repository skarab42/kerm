//! Bounded LRU cache for lazily fetched inline Markdown image thumbnails.

use std::collections::{HashMap, VecDeque};

use kerm_app::media::RgbaFrame;

/// Default maximum number of inline image entries retained in memory.
pub const MAX_INLINE_IMAGE_CACHE_ENTRIES: usize = 24;

/// Lifecycle state of an inline Markdown image thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineImageEntry {
    /// Fetch or decode is currently in flight.
    Loading,
    /// Decoded static RGBA frame ready for half-block rendering.
    Ready(RgbaFrame),
    /// Fetch or decode failed; kept cached to prevent retry loops until explicitly retried.
    Failed,
}

/// Bounded LRU cache mapping external image URLs to [`InlineImageEntry`] states.
#[derive(Debug, Clone)]
pub struct InlineImageCache {
    capacity: usize,
    entries: HashMap<String, InlineImageEntry>,
    order: VecDeque<String>,
}

impl Default for InlineImageCache {
    fn default() -> Self {
        Self::new(MAX_INLINE_IMAGE_CACHE_ENTRIES)
    }
}

impl InlineImageCache {
    /// Creates an empty cache with the given maximum entry capacity (clamped to at least `1`).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
        }
    }

    /// Returns the cached entry for `url`, if any.
    #[must_use]
    pub fn get(&self, url: &str) -> Option<&InlineImageEntry> {
        self.entries.get(url)
    }

    /// Returns the number of cached entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the cache contains no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Marks `url` as most recently used if present in the cache.
    pub fn touch(&mut self, url: &str) {
        if self.entries.contains_key(url) {
            self.bump_recency(url);
        }
    }

    /// Marks `url` as [`InlineImageEntry::Loading`] if absent and returns `true`.
    ///
    /// Returns `false` if `url` is already `Loading`, `Ready`, or `Failed` (preventing duplicate
    /// fetches and automatic retry loops).
    pub fn begin_load(&mut self, url: &str) -> bool {
        if self.entries.contains_key(url) {
            return false;
        }
        self.insert_entry(url, InlineImageEntry::Loading);
        true
    }

    /// Transitions a [`InlineImageEntry::Failed`] entry back to [`InlineImageEntry::Loading`]
    /// when the user explicitly re-expands a failed image, returning `true` if a retry started.
    pub fn retry_if_failed(&mut self, url: &str) -> bool {
        if !matches!(self.entries.get(url), Some(InlineImageEntry::Failed)) {
            return false;
        }
        self.insert_entry(url, InlineImageEntry::Loading);
        true
    }

    /// Stores a decoded [`RgbaFrame`] for `url`, updating recency and evicting LRU entries if
    /// over capacity.
    pub fn mark_loaded(&mut self, url: &str, frame: RgbaFrame) {
        self.insert_entry(url, InlineImageEntry::Ready(frame));
    }

    /// Marks `url` as [`InlineImageEntry::Failed`], updating recency and evicting LRU entries if
    /// over capacity.
    pub fn mark_failed(&mut self, url: &str) {
        self.insert_entry(url, InlineImageEntry::Failed);
    }

    /// Clears all cached entries (e.g. on workspace switch or logout).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    fn insert_entry(&mut self, url: &str, entry: InlineImageEntry) {
        self.entries.insert(url.to_owned(), entry);
        self.bump_recency(url);
        self.evict_if_needed();
    }

    fn bump_recency(&mut self, url: &str) {
        self.order.retain(|existing| existing != url);
        self.order.push_back(url.to_owned());
    }

    fn evict_if_needed(&mut self) {
        while self.entries.len() > self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use kerm_app::media::RgbaFrame;

    use super::{InlineImageCache, InlineImageEntry, MAX_INLINE_IMAGE_CACHE_ENTRIES};

    fn sample_frame(r: u8) -> RgbaFrame {
        RgbaFrame {
            width: 2,
            height: 2,
            rgba: vec![r, 0, 0, 255, r, 0, 0, 255, r, 0, 0, 255, r, 0, 0, 255],
        }
    }

    #[test]
    fn begin_load_deduplicates_loading_ready_and_failed_entries() {
        let mut cache = InlineImageCache::default();
        assert_eq!(cache.capacity, MAX_INLINE_IMAGE_CACHE_ENTRIES);
        assert!(cache.is_empty());

        let url = "https://cdn.example.com/a.png";
        assert!(cache.begin_load(url));
        assert_eq!(cache.get(url), Some(&InlineImageEntry::Loading));
        assert!(!cache.begin_load(url));

        let frame = sample_frame(200);
        cache.mark_loaded(url, frame.clone());
        assert_eq!(cache.get(url), Some(&InlineImageEntry::Ready(frame)));
        assert!(!cache.begin_load(url));

        let bad = "https://cdn.example.com/bad.png";
        assert!(cache.begin_load(bad));
        cache.mark_failed(bad);
        assert_eq!(cache.get(bad), Some(&InlineImageEntry::Failed));
        assert!(!cache.begin_load(bad));
    }

    #[test]
    fn retry_if_failed_only_restarts_failed_entries() {
        let mut cache = InlineImageCache::new(4);
        let url_missing = "https://cdn.example.com/missing.png";
        let url_loading = "https://cdn.example.com/loading.png";
        let url_ready = "https://cdn.example.com/ready.png";
        let url_failed = "https://cdn.example.com/failed.png";

        assert!(!cache.retry_if_failed(url_missing));

        assert!(cache.begin_load(url_loading));
        assert!(!cache.retry_if_failed(url_loading));

        cache.mark_loaded(url_ready, sample_frame(10));
        assert!(!cache.retry_if_failed(url_ready));

        cache.mark_failed(url_failed);
        assert!(cache.retry_if_failed(url_failed));
        assert_eq!(cache.get(url_failed), Some(&InlineImageEntry::Loading));
        assert!(!cache.retry_if_failed(url_failed));
    }

    #[test]
    fn evicts_least_recently_used_entry_when_over_capacity() {
        let mut cache = InlineImageCache::new(2);
        let u1 = "https://cdn.example.com/1.png";
        let u2 = "https://cdn.example.com/2.png";
        let u3 = "https://cdn.example.com/3.png";

        cache.mark_loaded(u1, sample_frame(1));
        cache.mark_loaded(u2, sample_frame(2));
        // Touch u1 so u2 becomes the least recently used entry.
        cache.touch(u1);
        cache.mark_loaded(u3, sample_frame(3));

        assert_eq!(cache.len(), 2);
        assert!(cache.get(u1).is_some());
        assert!(cache.get(u2).is_none());
        assert!(cache.get(u3).is_some());
    }

    #[test]
    fn clear_removes_all_entries_and_allows_reload() {
        let mut cache = InlineImageCache::new(4);
        let url = "https://cdn.example.com/x.png";
        cache.mark_loaded(url, sample_frame(42));
        assert_eq!(cache.len(), 1);

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.get(url), None);
        assert!(cache.begin_load(url));
    }
}
