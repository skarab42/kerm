//! State and candidate ranking for the `/msg` DM user picker and `Ctrl+K` New DM entries.

use kerm_chat_api::models::{channel::Channel, user::User};
pub(crate) use kerm_chat_core::lookup::{DmCandidate, DmPickerItem, SwitcherItem};
use kerm_chat_core::{
    lookup,
    model::{is_deactivated_dm, is_self_dm},
};
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, ChannelEntry, Overlay};

/// Interactive state for the `/msg` user & group message search modal.
#[derive(Debug, Clone, Default)]
pub(crate) struct DmPickerState {
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) loading: bool,
    pub(crate) group_loading: bool,
    pub(crate) request_id: u64,
    pub(crate) results: Vec<User>,
    pub(crate) group_results: Vec<Channel>,
    pub(crate) selected_peers: Vec<Uuid>,
    pub(crate) limit_notice: Option<String>,
    pub(crate) pending_message: Option<String>,
}

impl PartialEq for DmPickerState {
    fn eq(&self, other: &Self) -> bool {
        self.query == other.query
            && self.selected == other.selected
            && self.loading == other.loading
            && self.group_loading == other.group_loading
            && self.request_id == other.request_id
            && self.selected_peers == other.selected_peers
            && self.limit_notice == other.limit_notice
            && self.pending_message == other.pending_message
            && self.results.len() == other.results.len()
            && self
                .results
                .iter()
                .zip(&other.results)
                .all(|(a, b)| a.id == b.id && a.username == b.username)
            && self.group_results.len() == other.group_results.len()
            && self
                .group_results
                .iter()
                .zip(&other.group_results)
                .all(|(a, b)| a.id == b.id && a.display_name == b.display_name)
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
        matches!(&self.overlay, Overlay::DmPicker(picker) if picker.loading || picker.group_loading)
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

    /// Returns the existing 1-on-1 DM channel UUID with `user_id`, including hidden DMs still
    /// present in `self.channels`.
    #[must_use]
    pub(crate) fn existing_dm_for_user(&self, user_id: Uuid) -> Option<Uuid> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::existing_dm_in_channels(&self.channels, me_id, user_id)
    }

    /// Returns `true` when `user_id` matches the authenticated user.
    #[must_use]
    pub(crate) fn is_me(&self, user_id: Uuid) -> bool {
        self.me.as_ref().is_some_and(|me| me.id == user_id)
    }

    /// Returns `true` when `channel` is the authenticated user's Self-DM.
    #[must_use]
    pub(crate) fn is_self_dm(&self, channel: &Channel) -> bool {
        is_self_dm(channel, self.me.as_ref().map(|me| me.id))
    }

    /// Formats a sanitized channel display label, appending the localized `(you)` suffix
    /// when `entry` is the authenticated user's Self-DM.
    #[must_use]
    pub(crate) fn format_channel_label(&self, entry: &ChannelEntry) -> String {
        let label = crate::format::sanitize_terminal_text(&entry.label);
        if self.is_self_dm(&entry.channel) {
            format!("{label} {}", t!("sidebar.self_dm_suffix"))
        } else {
            label
        }
    }

    /// Returns `true` when `channel_id` is a 1-on-1 DM with a deactivated peer (`delete_at > 0`).
    #[must_use]
    pub(crate) fn is_channel_deactivated_dm(&self, channel_id: Uuid) -> bool {
        let me_id = self.me.as_ref().map(|me| me.id);
        self.channels
            .iter()
            .find(|ch| ch.id == channel_id)
            .is_some_and(|ch| is_deactivated_dm(ch, me_id, &self.users))
    }

    /// Returns `true` when the active channel is a 1-on-1 DM with a deactivated peer.
    #[must_use]
    pub(crate) fn is_active_channel_deactivated_dm(&self) -> bool {
        self.active_channel_id
            .is_some_and(|id| self.is_channel_deactivated_dm(id))
    }

    /// Returns `true` when the open thread belongs to a 1-on-1 DM with a deactivated peer.
    #[must_use]
    pub(crate) fn is_thread_deactivated_dm(&self) -> bool {
        self.thread
            .as_deref()
            .is_some_and(|thread| self.is_channel_deactivated_dm(thread.session.channel_id))
    }

    /// Returns `true` when the main (`in_thread = false`) or thread (`in_thread = true`) composer
    /// targets a deactivated 1-on-1 DM or an unjoined public channel preview and must reject
    /// outgoing messages.
    #[must_use]
    pub(crate) fn is_composer_read_only(&self, in_thread: bool) -> bool {
        if in_thread {
            self.is_thread_previewing() || self.is_thread_deactivated_dm()
        } else {
            self.is_previewing_channel() || self.is_active_channel_deactivated_dm()
        }
    }

    /// Finds an active cached user whose username matches `needle` case-insensitively,
    /// excluding deleted accounts (the authenticated user is eligible for Self-DM).
    #[must_use]
    pub(crate) fn find_exact_cached_user(&self, needle: &str) -> Option<Uuid> {
        lookup::find_exact_cached_user(&self.users, needle)
    }

    /// Returns deduplicated, locally filtered, deterministically ranked DM/GM picker items
    /// combining users and (when no peers are selected) active Group Messages.
    #[must_use]
    pub(crate) fn dm_picker_items<'a>(
        &'a self,
        picker: &'a DmPickerState,
    ) -> Vec<DmPickerItem<'a>> {
        let ctx = lookup::DmPickerLookupContext {
            remote_users: &picker.results,
            cached_users: &self.users,
            entries: &self.channel_entries,
            remote_groups: &picker.group_results,
            local_channels: &self.channels,
            me_id: self.me.as_ref().map(|m| m.id),
        };
        lookup::dm_picker_items(&ctx, &picker.query, picker.selected_peers.is_empty())
    }

    /// Returns Quick Switcher items: joined channels/DMs first, then unjoined non-archived public
    /// channels, then cached workspace users without an existing DM.
    #[must_use]
    pub(crate) fn filtered_switcher_items<'a>(
        &'a self,
        raw_query: &str,
        unjoined_channels: &'a [Channel],
    ) -> Vec<SwitcherItem<'a>> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::filtered_switcher_items(
            &self.channel_entries,
            unjoined_channels,
            &self.users,
            me_id,
            raw_query,
        )
    }
}
