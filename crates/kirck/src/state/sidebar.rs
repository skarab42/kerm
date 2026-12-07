//! Sidebar grouping, channel resolution, and selection helpers on [`AppState`].

use std::collections::HashSet;

use kchat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary, compute_channel_unread},
    thread::ThreadSummary,
    user::PresenceState,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, ChannelEntry, SidebarRow};

impl AppState {
    /// Returns the currently active channel entry, if one is open.
    #[must_use]
    pub(crate) fn active_channel(&self) -> Option<&ChannelEntry> {
        let id = self.active_channel_id?;
        self.sidebar_rows.iter().find_map(|row| match row {
            SidebarRow::Channel(entry) if entry.channel.id == id => Some(entry.as_ref()),
            SidebarRow::Spacer
            | SidebarRow::Header(_)
            | SidebarRow::Thread(_)
            | SidebarRow::Channel(_) => None,
        })
    }

    /// Returns the channel UUID currently highlighted in the sidebar.
    #[must_use]
    pub(crate) fn selected_channel_id(&self) -> Option<Uuid> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Channel(entry)) => Some(entry.channel.id),
            _ => None,
        }
    }

    /// Returns the unread thread summary currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_thread_summary(&self) -> Option<&ThreadSummary> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Thread(summary)) => Some(summary.as_ref()),
            _ => None,
        }
    }

    /// Removes `thread_id` from the unread threads list and refreshes the sidebar if present.
    pub(crate) fn mark_unread_thread_read(&mut self, thread_id: Uuid) {
        let before = self.unread_threads.len();
        self.unread_threads.retain(|t| t.id != thread_id);
        if self.unread_threads.len() != before {
            self.rebuild_sidebar();
        }
    }

    /// Moves sidebar highlight to the next/previous selectable row (unread thread or channel).
    pub(crate) fn move_sidebar(&mut self, delta: isize) {
        let indices: Vec<usize> = self
            .sidebar_rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| {
                matches!(row, SidebarRow::Channel(_) | SidebarRow::Thread(_)).then_some(idx)
            })
            .collect();

        if indices.is_empty() {
            return;
        }

        let current_pos = indices
            .iter()
            .position(|&idx| idx == self.selected_row)
            .unwrap_or(0);
        let len = indices.len().cast_signed();
        let next_pos = (current_pos.cast_signed() + delta).rem_euclid(len);
        if let Ok(pos) = usize::try_from(next_pos) {
            self.selected_row = indices[pos];
        }
    }

    /// Moves sidebar highlight to the row matching `channel_id`, returning `true` if found.
    pub(crate) fn select_channel_by_id(&mut self, channel_id: Uuid) -> bool {
        if let Some(pos) = self.sidebar_rows.iter().position(
            |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == channel_id),
        ) {
            self.selected_row = pos;
            true
        } else {
            false
        }
    }

    /// Iterates over all channel entries currently present in the sidebar.
    pub(super) fn sidebar_entries(&self) -> impl Iterator<Item = &ChannelEntry> {
        self.sidebar_rows.iter().filter_map(|row| match row {
            SidebarRow::Channel(entry) => Some(entry.as_ref()),
            SidebarRow::Spacer | SidebarRow::Header(_) | SidebarRow::Thread(_) => None,
        })
    }

    /// Rebuilds the grouped sidebar rows (Favorites, Channels, Direct Messages)
    /// while preserving the highlighted channel by UUID.
    pub(crate) fn rebuild_sidebar(&mut self) {
        let prev_selected = self.selected_channel_id();
        let fav_ids = self.favorite_channel_ids();
        let mut favorites = Vec::new();
        let mut channels = Vec::new();
        let mut dms = Vec::new();

        for channel in &self.channels {
            let entry = self.build_channel_entry(channel);
            if fav_ids.contains(&channel.id) {
                favorites.push(entry);
            } else if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
                dms.push(entry);
            } else {
                channels.push(entry);
            }
        }

        favorites.sort_by_key(|entry| entry.label.to_lowercase());
        channels.sort_by_key(|entry| entry.label.to_lowercase());
        dms.sort_by_key(|entry| std::cmp::Reverse(entry.channel.last_post_at));

        let mut rows = Vec::new();
        push_section(&mut rows, &t!("sidebar.favorites"), favorites);
        push_section(&mut rows, &t!("sidebar.channels"), channels);
        push_section(&mut rows, &t!("sidebar.direct_messages"), dms);
        push_threads_section(&mut rows, &t!("sidebar.threads"), &self.unread_threads);

        self.sidebar_rows = rows;
        self.restore_selection(prev_selected);
    }

    fn favorite_channel_ids(&self) -> HashSet<Uuid> {
        self.categories
            .iter()
            .filter(|cat| cat.kind == "favorites")
            .flat_map(|cat| cat.channel_ids.iter().copied())
            .collect()
    }

    fn build_channel_entry(&self, channel: &Channel) -> ChannelEntry {
        let unread = self
            .members
            .get(&channel.id)
            .map_or_else(ChannelUnreadSummary::default, |member| {
                compute_channel_unread(channel, member)
            });

        let (label, peer_status) = self.resolve_channel_label(channel);
        ChannelEntry {
            channel: channel.clone(),
            unread,
            label,
            peer_status,
        }
    }

    fn resolve_channel_label(&self, channel: &Channel) -> (String, Option<PresenceState>) {
        if channel.kind == ChannelType::Direct
            && let Some(peer_id) = dm_peer_id(&channel.name, self.me.as_ref().map(|m| m.id))
        {
            let name = self
                .users
                .get(&peer_id)
                .map_or_else(|| channel.name.clone(), |u| u.display_label().to_owned());
            let status = self.statuses.get(&peer_id).cloned();
            return (name, status);
        }

        let label = if channel.display_name.trim().is_empty() {
            channel.name.clone()
        } else {
            channel.display_name.clone()
        };
        (label, None)
    }

    fn restore_selection(&mut self, prev_selected: Option<Uuid>) {
        if let Some(target) = prev_selected.or(self.active_channel_id)
            && let Some(pos) = self.sidebar_rows.iter().position(
                |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == target),
            )
        {
            self.selected_row = pos;
            return;
        }
        if let Some(first) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Channel(_)))
        {
            self.selected_row = first;
        }
    }
}

fn push_threads_section(rows: &mut Vec<SidebarRow>, title: &str, items: &[ThreadSummary]) {
    if items.is_empty() {
        return;
    }
    if !rows.is_empty() {
        rows.push(SidebarRow::Spacer);
    }
    let mut sorted: Vec<ThreadSummary> = items.to_vec();
    sorted.sort_by_key(|t| std::cmp::Reverse(t.last_reply_at));
    rows.push(SidebarRow::Header(title.to_owned()));
    rows.extend(
        sorted
            .into_iter()
            .map(|summary| SidebarRow::Thread(Box::new(summary))),
    );
}

fn push_section(rows: &mut Vec<SidebarRow>, title: &str, items: Vec<ChannelEntry>) {
    if items.is_empty() {
        return;
    }
    if !rows.is_empty() {
        rows.push(SidebarRow::Spacer);
    }
    rows.push(SidebarRow::Header(title.to_owned()));
    rows.extend(
        items
            .into_iter()
            .map(|entry| SidebarRow::Channel(Box::new(entry))),
    );
}

/// Extracts the other user's UUID from a kChat DM channel slug (`<uuid_a>__<uuid_b>`).
#[must_use]
pub(crate) fn dm_peer_id(channel_name: &str, me_id: Option<Uuid>) -> Option<Uuid> {
    let (left, right) = channel_name.split_once("__")?;
    let a = Uuid::parse_str(left).ok()?;
    let b = Uuid::parse_str(right).ok()?;
    match me_id {
        Some(me) if a == me => Some(b),
        Some(me) if b == me => Some(a),
        _ => Some(a),
    }
}
