//! Per-post horizontal scroll state and inline scrollbar hit-testing for [`MessageStreamState`].

use ratatui::layout::Rect;
use uuid::Uuid;

use super::MessageStreamState;
use crate::state::InlineScrollbarHit;

impl MessageStreamState {
    /// Returns the current horizontal scroll offset for `post_id` (0 when un-scrolled).
    #[must_use]
    pub(crate) fn post_scroll_x(&self, post_id: Uuid) -> u16 {
        self.post_scroll_x.get(&post_id).copied().unwrap_or(0)
    }

    /// Returns the cached maximum horizontal overflow for `post_id` (0 when it fits).
    #[must_use]
    pub(crate) fn post_max_scroll_x(&self, post_id: Uuid) -> u16 {
        self.render_cache
            .borrow()
            .post_max_scroll_x
            .get(&post_id)
            .copied()
            .unwrap_or(0)
    }

    /// Returns `true` when `post_id` currently has a wide block that overflows horizontally.
    #[must_use]
    pub(crate) fn post_has_horizontal_overflow(&self, post_id: Uuid) -> bool {
        self.post_max_scroll_x(post_id) > 0
    }

    /// Scrolls `post_id` horizontally by `delta` columns, clamping to its cached overflow.
    ///
    /// Returns `true` and invalidates the render cache only when the clamped offset changed.
    pub(crate) fn scroll_post_horizontal(&mut self, post_id: Uuid, delta: i16) -> bool {
        let max = self.post_max_scroll_x(post_id);
        if max == 0 {
            return false;
        }
        let cur = self.post_scroll_x(post_id).min(max);
        let next = if delta < 0 {
            cur.saturating_sub(delta.unsigned_abs())
        } else {
            cur.saturating_add(delta.unsigned_abs()).min(max)
        };
        self.set_post_scroll_x(post_id, next)
    }

    /// Sets `post_id`'s horizontal scroll offset to `target` (clamped to cached overflow).
    pub(crate) fn set_post_scroll_x(&mut self, post_id: Uuid, target: u16) -> bool {
        let max = self.post_max_scroll_x(post_id);
        if max == 0 {
            return false;
        }
        let clamped = target.min(max);
        if clamped == self.post_scroll_x(post_id) {
            return false;
        }
        if clamped == 0 {
            self.post_scroll_x.remove(&post_id);
        } else {
            self.post_scroll_x.insert(post_id, clamped);
        }
        self.bump_revision();
        true
    }

    /// Returns the inline horizontal scrollbar hit target under `(pos_x, pos_y)`, if any.
    #[must_use]
    pub(crate) fn hit_inline_scrollbar(
        &self,
        pos_x: u16,
        pos_y: u16,
        stream: Rect,
        top_line: u16,
    ) -> Option<InlineScrollbarHit> {
        let line = top_line.saturating_add(pos_y.saturating_sub(stream.y));
        let rel_col = pos_x.saturating_sub(stream.x);
        self.render_cache
            .borrow()
            .scrollbar_hits
            .iter()
            .copied()
            .find(|hit| {
                hit.visual_line == line
                    && rel_col >= hit.start_col
                    && rel_col < hit.start_col.saturating_add(hit.width)
            })
    }
}
