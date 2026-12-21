//! Interactive state for the channel Pinned Posts modal overlay (`/pins`, `Alt+p`).

use kerm_chat_api::models::post::Post;
use kerm_chat_core::messages::is_deleted_post;
use kerm_tui::wrap_index;
use uuid::Uuid;

/// Interactive state for `Overlay::PinnedPosts` (`/pins`, `/pinned`, `Alt+p`).
#[derive(Debug, Clone)]
pub(crate) struct PinnedModalState {
    pub(crate) channel_id: Uuid,
    pub(crate) channel_label: String,
    pub(crate) loading: bool,
    pub(crate) posts: Vec<Post>,
    pub(crate) selected: usize,
    pub(crate) error: Option<String>,
    pub(crate) request_id: u64,
}

impl PinnedModalState {
    /// Creates a new pinned-posts modal in its initial loading state for `channel_id`.
    #[must_use]
    pub(crate) const fn loading(channel_id: Uuid, channel_label: String, request_id: u64) -> Self {
        Self {
            channel_id,
            channel_label,
            loading: true,
            posts: Vec::new(),
            selected: 0,
            error: None,
            request_id,
        }
    }

    /// Clamps `selected` to the valid range of `posts`.
    pub(crate) const fn clamp_selected(&mut self) {
        super::overlays::clamp_list_index(&mut self.selected, self.posts.len());
    }

    /// Returns the currently highlighted pinned post, if any.
    #[must_use]
    pub(crate) fn selected_post(&self) -> Option<&Post> {
        self.posts.get(self.selected)
    }

    /// Moves the highlighted pinned post selection by `delta` with wrap-around.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, self.posts.len()) {
            self.selected = next;
        }
    }

    /// Selects the first pinned post, if any.
    pub(crate) const fn select_first(&mut self) {
        self.selected = 0;
    }

    /// Selects the last pinned post, if any.
    pub(crate) const fn select_last(&mut self) {
        self.selected = self.posts.len().saturating_sub(1);
    }

    /// Applies a realtime `post_edited` event to `posts` when it targets this modal's channel,
    /// inserting or updating pinned posts (newest-first) and removing unpinned or deleted posts.
    pub(crate) fn upsert_or_remove_from_edit(&mut self, post: &Post) {
        if post.channel_id != self.channel_id {
            return;
        }
        if is_deleted_post(post) || !post.is_pinned {
            self.posts.retain(|existing| existing.id != post.id);
            self.clamp_selected();
            return;
        }
        if let Some(slot) = self.posts.iter_mut().find(|p| p.id == post.id) {
            *slot = post.clone();
        } else {
            self.posts.push(post.clone());
        }
        self.sort_newest_first();
        self.clamp_selected();
    }

    /// Removes a deleted post from `posts` when it targets this modal's channel.
    pub(crate) fn remove_post(&mut self, channel_id: Uuid, post_id: Uuid) {
        if channel_id != self.channel_id {
            return;
        }
        self.posts.retain(|existing| existing.id != post_id);
        self.clamp_selected();
    }

    /// Sorts `posts` newest-first by `create_at`, breaking ties by `id` descending
    /// (matching [`kerm_chat_core::lookup::ordered_pinned_posts`]).
    pub(crate) fn sort_newest_first(&mut self) {
        self.posts
            .sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
    }
}

impl PartialEq for PinnedModalState {
    fn eq(&self, other: &Self) -> bool {
        self.channel_id == other.channel_id
            && self.channel_label == other.channel_label
            && self.loading == other.loading
            && self.selected == other.selected
            && self.error == other.error
            && self.request_id == other.request_id
            && posts_equal(&self.posts, &other.posts)
    }
}

impl Eq for PinnedModalState {}

fn posts_equal(a: &[Post], b: &[Post]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(lhs, rhs)| {
            lhs.id == rhs.id && lhs.message == rhs.message && lhs.is_pinned == rhs.is_pinned
        })
}
