//! Fuzzy channel/DM/workspace lookup, Quick Switcher filtering, and slash completions.

use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelType},
    server::Server,
};
use uuid::Uuid;

use super::{AppState, ChannelEntry, dm_peer_id};

impl AppState {
    /// Finds the best matching channel in the active workspace (`#` optional, case-insensitive).
    #[must_use]
    pub(crate) fn find_channel_by_query(&self, raw_query: &str) -> Option<Uuid> {
        let needle = raw_query.trim().trim_start_matches('#').to_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.sidebar_entries()
            .filter_map(|entry| {
                let rank = best_rank(&[&entry.label, &entry.channel.name], &needle)?;
                Some((rank, entry.channel.id))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, id)| id)
    }

    /// Finds the best matching existing DM channel for a user (`@` optional, case-insensitive).
    #[must_use]
    pub(crate) fn find_dm_by_user(&self, raw_query: &str) -> Option<Uuid> {
        let needle = raw_query.trim().trim_start_matches('@').to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let me_id = self.me.as_ref().map(|m| m.id);
        self.sidebar_entries()
            .filter(|entry| entry.channel.kind == ChannelType::Direct)
            .filter_map(|entry| {
                let rank = self.dm_match_rank(entry, me_id, &needle)?;
                Some((rank, entry.channel.id))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, id)| id)
    }

    fn dm_match_rank(&self, entry: &ChannelEntry, me_id: Option<Uuid>, needle: &str) -> Option<u8> {
        let mut best = match_rank(&entry.label, needle);
        if let Some(peer_id) = dm_peer_id(&entry.channel.name, me_id)
            && let Some(user) = self.users.get(&peer_id)
        {
            let user_rank = best_rank(
                &[
                    &user.username,
                    user.nickname.as_deref().unwrap_or(""),
                    user.display_label(),
                ],
                needle,
            );
            best = min_option(best, user_rank);
        }
        best
    }

    /// Finds the best matching custom sidebar category by display name (case-insensitive).
    #[must_use]
    pub(crate) fn find_custom_category_by_query(
        &self,
        raw_query: &str,
    ) -> Option<&ChannelCategory> {
        let needle = raw_query.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.categories
            .iter()
            .filter(|cat| cat.kind == "custom")
            .filter_map(|cat| Some((match_rank(&cat.display_name, &needle)?, cat)))
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, cat)| cat)
    }

    /// Finds the best matching accessible workspace by subdomain or display name.
    #[must_use]
    pub(crate) fn find_server_by_query(&self, raw_query: &str) -> Option<&Server> {
        let needle = raw_query.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.servers
            .iter()
            .filter_map(|srv| {
                let rank = best_rank(&[srv.name.as_str(), &srv.display_name], &needle)?;
                Some((rank, srv))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, srv)| srv)
    }

    /// Returns all sidebar channel entries matching the Quick Switcher query.
    #[must_use]
    pub(crate) fn filtered_switcher_entries(&self, raw_query: &str) -> Vec<&ChannelEntry> {
        let needle = raw_query
            .trim()
            .trim_start_matches(['#', '@'])
            .to_lowercase();
        if needle.is_empty() {
            return self.sidebar_entries().collect();
        }
        let mut ranked: Vec<(u8, usize, &ChannelEntry)> = self
            .sidebar_entries()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let rank = best_rank(&[&entry.label, &entry.channel.name], &needle)?;
                Some((rank, idx, entry))
            })
            .collect();
        ranked.sort_by_key(|(rank, idx, _)| (*rank, *idx));
        ranked.into_iter().map(|(_, _, entry)| entry).collect()
    }

    /// Computes inline autocomplete candidates for the current composer buffer.
    #[must_use]
    pub(crate) fn slash_completions(&self) -> Vec<crate::command::SlashCompletion> {
        let lines = self.composer.lines();
        if lines.len() != 1 {
            return Vec::new();
        }
        let channels: Vec<String> = self
            .sidebar_entries()
            .filter(|e| e.channel.kind != ChannelType::Direct)
            .map(|e| crate::format::sanitize_terminal_text(&e.channel.name))
            .collect();
        let me_id = self.me.as_ref().map(|m| m.id);
        let dm_users: Vec<String> = self
            .sidebar_entries()
            .filter(|e| e.channel.kind == ChannelType::Direct)
            .map(|e| {
                let raw = dm_peer_id(&e.channel.name, me_id)
                    .and_then(|uid| self.users.get(&uid))
                    .map_or(e.label.as_str(), |u| u.username.as_str());
                crate::format::sanitize_terminal_text(raw)
            })
            .collect();
        let workspaces: Vec<String> = self
            .servers
            .iter()
            .map(|s| crate::format::sanitize_terminal_text(s.name.as_str()))
            .collect();
        let categories: Vec<String> = self
            .categories
            .iter()
            .filter(|cat| cat.kind == "custom")
            .map(|cat| crate::format::sanitize_terminal_text(&cat.display_name))
            .filter(|name| !name.trim().is_empty())
            .collect();
        let ctx = crate::command::CompletionContext {
            channels: &channels,
            dm_users: &dm_users,
            categories: &categories,
            workspaces: &workspaces,
        };
        crate::command::complete_slash(&lines[0], &ctx)
    }
}

fn match_rank(candidate: &str, needle: &str) -> Option<u8> {
    let lower = candidate.to_lowercase();
    if lower == needle {
        Some(0)
    } else if lower.starts_with(needle) {
        Some(1)
    } else if lower.contains(needle) {
        Some(2)
    } else {
        None
    }
}

fn best_rank(candidates: &[&str], needle: &str) -> Option<u8> {
    candidates
        .iter()
        .filter_map(|candidate| match_rank(candidate, needle))
        .min()
}

fn min_option(a: Option<u8>, b: Option<u8>) -> Option<u8> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}
