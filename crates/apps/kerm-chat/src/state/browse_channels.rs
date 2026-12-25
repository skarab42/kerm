//! State and domain helpers for the `/browse` channel browser modal, `Ctrl+K` unjoined public
//! channel discovery, and Public Channel Preview Mode.

use std::collections::HashSet;

use kerm_chat_api::models::channel::Channel;
use kerm_chat_core::channel_lifecycle::{
    BrowseChannelFilter, BrowseChannelRow, channel_display_name, filter_browsed_channels,
};
use uuid::Uuid;

use super::{AppState, Overlay};

/// Interactive state for the `/browse` workspace channel browser modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct BrowseChannelsModalState {
    pub(crate) query: String,
    pub(crate) filter: BrowseChannelFilter,
    pub(crate) hide_joined: bool,
    pub(crate) channels: Vec<Channel>,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    pub(crate) selected: usize,
    pub(crate) search_gen: u64,
}

impl AppState {
    /// Allocates a new monotonic generation counter for `/browse` channel search requests.
    pub(crate) const fn next_browse_channels_gen(&mut self) -> u64 {
        self.browse_channels_gen = self.browse_channels_gen.wrapping_add(1);
        self.browse_channels_gen
    }

    /// Allocates a new monotonic generation counter for Quick Switcher public channel fetches.
    pub(crate) const fn next_switcher_channels_gen(&mut self) -> u64 {
        self.switcher_channels_gen = self.switcher_channels_gen.wrapping_add(1);
        self.switcher_channels_gen
    }

    /// Returns `true` when `/browse` is open and awaiting a server response.
    #[must_use]
    pub(crate) fn is_browse_channels_loading(&self) -> bool {
        matches!(&self.overlay, Overlay::BrowseChannels(modal) if modal.loading)
    }

    /// Returns the set of joined channel IDs in the active workspace.
    #[must_use]
    pub(crate) fn joined_channel_ids(&self) -> HashSet<Uuid> {
        self.channel_entries
            .iter()
            .map(|entry| entry.channel.id)
            .collect()
    }

    /// Filters and ranks the currently loaded channels in `modal` via `kerm-chat-core`.
    #[must_use]
    pub(crate) fn browse_channels_rows<'a>(
        &self,
        modal: &'a BrowseChannelsModalState,
    ) -> Vec<BrowseChannelRow<'a>> {
        let joined_ids = self.joined_channel_ids();
        filter_browsed_channels(
            &modal.channels,
            &joined_ids,
            modal.filter,
            modal.hide_joined,
            &modal.query,
        )
    }

    /// Returns `true` when currently previewing an unjoined public channel.
    #[must_use]
    pub(crate) const fn is_previewing_channel(&self) -> bool {
        self.preview_channel.is_some()
    }

    /// Returns `true` when `channel_id` is the currently previewed unjoined public channel.
    #[must_use]
    pub(crate) fn is_channel_previewed(&self, channel_id: Uuid) -> bool {
        self.preview_channel
            .as_ref()
            .is_some_and(|ch| ch.id == channel_id)
    }

    /// Returns `true` when `channel_id` is an unjoined public channel currently in preview mode.
    #[must_use]
    pub(crate) fn is_unjoined_preview_channel(&self, channel_id: Uuid) -> bool {
        self.is_channel_previewed(channel_id) && !self.has_channel_entry(channel_id)
    }

    /// Returns `true` when the viewer can manage members (add/promote/remove) in `channel_id`.
    ///
    /// Unjoined previewed public channels are strictly read-only.
    #[must_use]
    pub(crate) fn can_manage_channel_members(&self, channel_id: Uuid) -> bool {
        if self.is_unjoined_preview_channel(channel_id) {
            return false;
        }
        let viewer_is_guest = self
            .me
            .as_ref()
            .is_some_and(kerm_chat_api::models::user::CurrentUser::is_guest);
        kerm_chat_core::channel_info::can_manage_channel_members(
            self.channel_kind(channel_id),
            viewer_is_guest,
        )
    }

    /// Returns `true` when the open thread belongs to the currently previewed unjoined channel.
    #[must_use]
    pub(crate) fn is_thread_previewing(&self) -> bool {
        self.thread
            .as_deref()
            .is_some_and(|thread| self.is_channel_previewed(thread.session.channel_id))
    }

    /// Returns the active [`Channel`] metadata, resolving from joined workspace channels or the
    /// currently previewed unjoined public channel.
    #[must_use]
    pub(crate) fn active_channel(&self) -> Option<&Channel> {
        let id = self.active_channel_id?;
        self.channel_or_preview(id)
    }

    /// Returns the formatted display target (e.g. `#general` or `@alice`) for the active joined or
    /// previewed channel.
    #[must_use]
    pub(crate) fn active_channel_display_target(&self) -> Option<String> {
        if let Some(entry) = self.active_channel_entry() {
            return Some(entry.display_target());
        }
        let ch = self.active_channel()?;
        Some(format!("#{}", channel_display_name(ch)))
    }
}
