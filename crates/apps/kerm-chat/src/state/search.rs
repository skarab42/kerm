//! Search & Saved modal fuzzy filtering and async result application on [`AppState`].

use std::cmp::Reverse;

use kerm_chat_api::models::post::{Post, PostList};
use kerm_tui::{FuzzyMatcher, FuzzyQuery};
use uuid::Uuid;

use super::{AppState, Overlay, SearchModalState, SearchTab};

/// Extracts ordered, non-deleted posts from a server [`PostList`] (preserving server order).
#[must_use]
fn ordered_posts_from_list(list: &PostList) -> Vec<Post> {
    list.order
        .iter()
        .filter_map(|id| list.posts.get(id))
        .filter(|post| post.delete_at.is_none_or(|ts| ts == 0))
        .cloned()
        .collect()
}

impl AppState {
    /// Allocates a new monotonic request ID for search and flagged-post modal queries.
    pub(crate) const fn next_search_request_id(&mut self) -> u64 {
        self.search_request_id = self.search_request_id.wrapping_add(1);
        self.search_request_id
    }

    /// Returns `true` when the Search/Saved modal needs periodic ticks (spinner or search debounce).
    #[must_use]
    pub(crate) fn is_search_loading(&self) -> bool {
        matches!(
            &self.overlay,
            Overlay::Search(s) if s.loading || (s.tab == SearchTab::Search && s.debounce_ticks > 0)
        )
    }

    /// Returns the posts currently visible in the active tab of `modal`.
    #[must_use]
    pub(crate) fn search_modal_visible_posts<'a>(
        &self,
        modal: &'a SearchModalState,
    ) -> Vec<&'a Post> {
        match modal.tab {
            SearchTab::Search => modal.results.iter().collect(),
            SearchTab::Saved => self.filtered_saved_posts(modal),
        }
    }

    /// Filters `modal.saved_posts` client-side via `kerm_tui::fuzzy` across message text,
    /// attachment summary, channel label/slug, and resolved author name.
    #[must_use]
    pub(crate) fn filtered_saved_posts<'a>(&self, modal: &'a SearchModalState) -> Vec<&'a Post> {
        let query = FuzzyQuery::new(modal.query().trim());
        if query.is_empty() {
            return modal.saved_posts.iter().collect();
        }
        let mut matcher = FuzzyMatcher::new();
        let mut ranked: Vec<(u32, usize, &'a Post)> = modal
            .saved_posts
            .iter()
            .enumerate()
            .filter_map(|(idx, post)| {
                let score = self.score_saved_post(post, &mut matcher, &query)?;
                Some((score, idx, post))
            })
            .collect();
        ranked.sort_by_key(|&(score, idx, _)| (Reverse(score), idx));
        ranked.into_iter().map(|(_, _, post)| post).collect()
    }

    fn score_saved_post(
        &self,
        post: &Post,
        matcher: &mut FuzzyMatcher,
        query: &FuzzyQuery,
    ) -> Option<u32> {
        let channel_label = self.channel_display_target(post.channel_id);
        let channel_slug = self
            .channels
            .iter()
            .find(|c| c.id == post.channel_id)
            .map_or("", |c| c.name.as_str());
        let author = self.post_author_label(post);
        let attachment = post.attachment_summary().unwrap_or_default();
        matcher.score_any(
            &[
                &post.message,
                &attachment,
                &channel_label,
                channel_slug,
                &author,
            ],
            query,
        )
    }

    /// Resolves a plain display label (without `#`/`🔒`/`@` prefix) for `channel_id`, preferring
    /// resolved sidebar entries so direct messages show the peer name instead of `<uuid>__<uuid>`.
    #[must_use]
    pub(crate) fn channel_display_label(&self, channel_id: Uuid) -> Option<String> {
        if let Some(label) = self
            .channel_entries
            .iter()
            .find(|e| e.channel.id == channel_id)
            .map(|e| e.label.trim())
            .filter(|s| !s.is_empty())
        {
            return Some(label.to_owned());
        }
        let ch = self.channels.iter().find(|c| c.id == channel_id)?;
        let raw = if ch.display_name.trim().is_empty() {
            ch.name.trim()
        } else {
            ch.display_name.trim()
        };
        (!raw.is_empty()).then(|| raw.to_owned())
    }

    /// Resolves a display target (`#channel`, `🔒 private`, `@dm`) for `channel_id`.
    #[must_use]
    pub(crate) fn channel_display_target(&self, channel_id: Uuid) -> String {
        if let Some(entry) = self
            .channel_entries
            .iter()
            .find(|e| e.channel.id == channel_id)
        {
            return entry.display_target();
        }
        self.channels
            .iter()
            .find(|c| c.id == channel_id)
            .map_or_default(|c| {
                let label = if c.display_name.trim().is_empty() {
                    c.name.as_str()
                } else {
                    c.display_name.as_str()
                };
                format!("{}{label}", super::channel_kind_glyph(c.kind))
            })
    }

    fn post_author_label(&self, post: &Post) -> String {
        if let Some(override_name) = post
            .is_from_integration()
            .then(|| post.author_override())
            .flatten()
        {
            return override_name.to_owned();
        }
        if let Some(me) = &self.me
            && me.id == post.user_id
        {
            return me.display_label().to_owned();
        }
        self.users
            .get(&post.user_id)
            .map_or_default(|u| u.display_label().to_owned())
    }

    /// Applies a fenced search-posts response to the active Search modal.
    pub(crate) fn apply_search_loaded(
        &mut self,
        generation: u64,
        request_id: u64,
        posts: &PostList,
        users: Vec<kerm_chat_api::models::user::User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.request_id == request_id
        {
            modal.results = ordered_posts_from_list(posts);
            modal.limitations.search = posts.has_limitation;
            if modal.tab == SearchTab::Search {
                modal.loading = false;
                modal.selected = 0;
            }
        }
    }

    /// Applies a fenced flagged-posts response to `flagged_post_ids` and the active Saved tab.
    pub(crate) fn apply_flagged_loaded(
        &mut self,
        generation: u64,
        request_id: u64,
        posts: &PostList,
        users: Vec<kerm_chat_api::models::user::User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if request_id != self.search_request_id {
            return;
        }
        self.flagged_post_ids = posts.posts.keys().copied().collect();
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.request_id == request_id
        {
            modal.saved_posts = ordered_posts_from_list(posts);
            modal.saved_loaded = true;
            modal.limitations.saved = posts.has_limitation;
            if modal.tab == SearchTab::Saved {
                modal.loading = false;
                modal.selected = 0;
            }
        }
    }

    /// Clears modal loading state and surfaces an error banner for a fenced search/flagged failure.
    pub(crate) fn apply_search_failed(
        &mut self,
        generation: u64,
        request_id: u64,
        message: String,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        let matched = if let Overlay::Search(modal) = &mut self.overlay
            && modal.request_id == request_id
        {
            modal.loading = false;
            true
        } else {
            false
        };
        if matched {
            self.set_error(message);
        }
    }

    /// Rolls back an optimistic bookmark/flag toggle on API failure and surfaces an error banner.
    ///
    /// Returns `false` and leaves state untouched if the failure belongs to an older workspace
    /// generation or was superseded by a newer toggle for the same post.
    pub(crate) fn apply_set_flagged_failed(
        &mut self,
        (generation, request_id): (u64, u64),
        post_id: Uuid,
        attempted_flagged: bool,
        message: String,
    ) -> bool {
        if generation != self.workspace_generation
            || self.bookmark_request_ids.get(&post_id) != Some(&request_id)
        {
            return false;
        }
        if attempted_flagged {
            self.flagged_post_ids.remove(&post_id);
        } else {
            self.flagged_post_ids.insert(post_id);
            if let Overlay::Search(modal) = &mut self.overlay {
                modal.saved_loaded = false;
            }
        }
        self.set_error(message);
        true
    }
}
