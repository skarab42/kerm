//! State and candidate ranking for the `/msg` DM user picker and `Ctrl+K` New DM entries.

use kerm_chat_api::models::{channel::Channel, user::User};
use kerm_chat_core::lookup;
pub(crate) use kerm_chat_core::lookup::{DmCandidate, SwitcherItem};
use uuid::Uuid;

use super::{AppState, Overlay};

/// Interactive state for the `/msg` user search & DM creation modal.
#[derive(Debug, Clone)]
pub(crate) struct DmPickerState {
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) loading: bool,
    pub(crate) request_id: u64,
    pub(crate) results: Vec<User>,
    pub(crate) pending_message: Option<String>,
}

impl PartialEq for DmPickerState {
    fn eq(&self, other: &Self) -> bool {
        self.query == other.query
            && self.selected == other.selected
            && self.loading == other.loading
            && self.request_id == other.request_id
            && self.pending_message == other.pending_message
            && self.results.len() == other.results.len()
            && self
                .results
                .iter()
                .zip(&other.results)
                .all(|(a, b)| a.id == b.id && a.username == b.username)
    }
}

impl Eq for DmPickerState {}

impl AppState {
    /// Allocates a new monotonic request ID for `/msg` user listing and search requests.
    pub(crate) const fn next_dm_search_request_id(&mut self) -> u64 {
        self.dm_search_request_id = self.dm_search_request_id.wrapping_add(1);
        self.dm_search_request_id
    }

    /// Returns `true` when the `/msg` DM picker is open and waiting for a server response.
    #[must_use]
    pub(crate) fn is_dm_picker_loading(&self) -> bool {
        matches!(&self.overlay, Overlay::DmPicker(picker) if picker.loading)
    }

    /// Ensures `channel` exists in `self.channels` and rebuilds the sidebar immediately so
    /// newly created DMs can be opened with zero blank delay while `RefreshChannels` syncs.
    pub(crate) fn ensure_channel_entry(&mut self, channel: Channel) {
        if !self
            .channels
            .iter()
            .any(|existing| existing.id == channel.id)
        {
            self.channels.push(channel);
        }
        self.rebuild_sidebar();
    }

    /// Returns the existing 1-on-1 DM channel UUID with `user_id`, if present in the sidebar.
    #[must_use]
    pub(crate) fn existing_dm_for_user(&self, user_id: Uuid) -> Option<Uuid> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::existing_dm_for_user(&self.channel_entries, me_id, user_id)
    }

    /// Finds an active cached user whose username matches `needle` case-insensitively,
    /// excluding the authenticated user and deleted accounts.
    #[must_use]
    pub(crate) fn find_exact_cached_user(&self, needle: &str) -> Option<Uuid> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::find_exact_cached_user(&self.users, me_id, needle)
    }

    /// Returns deduplicated, locally filtered, deterministically ranked DM picker candidates
    /// merging `picker.results` and cached `self.users`.
    #[must_use]
    pub(crate) fn dm_picker_candidates<'a>(
        &'a self,
        picker: &'a DmPickerState,
    ) -> Vec<DmCandidate<'a>> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::dm_picker_candidates(
            &picker.results,
            &self.users,
            &self.channel_entries,
            me_id,
            &picker.query,
        )
    }

    /// Returns Quick Switcher items: all matching channels/DMs first, followed by matching
    /// cached workspace users who do not yet have an open DM in the sidebar.
    #[must_use]
    pub(crate) fn filtered_switcher_items(&self, raw_query: &str) -> Vec<SwitcherItem<'_>> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::filtered_switcher_items(&self.channel_entries, &self.users, me_id, raw_query)
    }
}
