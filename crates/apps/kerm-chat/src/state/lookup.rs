//! Fuzzy channel/DM/workspace lookup, Quick Switcher filtering, and slash completions.

use std::{cmp::Reverse, collections::HashSet};

use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelType},
    server::Server,
};
use kerm_tui::{FuzzyMatcher, FuzzyQuery, InlineCycleState};
use ratatui_textarea::TextArea;
use uuid::Uuid;

use super::{AppState, ChannelEntry, dm_peer_id};

impl AppState {
    /// Finds the best matching channel in the active workspace (`#` optional, smart-case fuzzy).
    #[must_use]
    pub(crate) fn find_channel_by_query(&self, raw_query: &str) -> Option<Uuid> {
        let needle = raw_query.trim().trim_start_matches('#');
        let mut lookup = LookupMatcher::new(needle);
        if lookup.is_empty() {
            return None;
        }
        self.sidebar_entries()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let (exact, score) = lookup.score_any(&[&entry.label, &entry.channel.name])?;
                Some(((exact, score, Reverse(idx)), entry.channel.id))
            })
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, id)| id)
    }

    /// Finds the best matching existing DM channel for a user (`@` optional, smart-case fuzzy).
    #[must_use]
    pub(crate) fn find_dm_by_user(&self, raw_query: &str) -> Option<Uuid> {
        let needle = raw_query.trim().trim_start_matches('@');
        let mut lookup = LookupMatcher::new(needle);
        if lookup.is_empty() {
            return None;
        }
        let me_id = self.me.as_ref().map(|m| m.id);
        self.sidebar_entries()
            .enumerate()
            .filter(|(_, entry)| entry.channel.kind == ChannelType::Direct)
            .filter_map(|(idx, entry)| {
                let (exact, score) = self.dm_match_score(entry, me_id, &mut lookup)?;
                Some(((exact, score, Reverse(idx)), entry.channel.id))
            })
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, id)| id)
    }

    fn dm_match_score(
        &self,
        entry: &ChannelEntry,
        me_id: Option<Uuid>,
        lookup: &mut LookupMatcher,
    ) -> Option<(bool, u32)> {
        let mut best = lookup.score_any(&[&entry.label]);
        if let Some(peer_id) = dm_peer_id(&entry.channel.name, me_id)
            && let Some(user) = self.users.get(&peer_id)
        {
            let user_score = lookup.score_any(&[
                &user.username,
                user.nickname.as_deref().unwrap_or(""),
                user.display_label(),
            ]);
            best = best.max(user_score);
        }
        best
    }

    /// Finds the best matching custom sidebar category by display name (smart-case fuzzy).
    #[must_use]
    pub(crate) fn find_custom_category_by_query(
        &self,
        raw_query: &str,
    ) -> Option<&ChannelCategory> {
        let mut lookup = LookupMatcher::new(raw_query.trim());
        if lookup.is_empty() {
            return None;
        }
        self.categories
            .iter()
            .enumerate()
            .filter(|(_, cat)| cat.kind == "custom")
            .filter_map(|(idx, cat)| {
                let (exact, score) = lookup.score_any(&[&cat.display_name])?;
                Some(((exact, score, Reverse(idx)), cat))
            })
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, cat)| cat)
    }

    /// Finds the best matching accessible workspace by subdomain or display name.
    #[must_use]
    pub(crate) fn find_server_by_query(&self, raw_query: &str) -> Option<&Server> {
        let mut lookup = LookupMatcher::new(raw_query.trim());
        if lookup.is_empty() {
            return None;
        }
        self.servers
            .iter()
            .enumerate()
            .filter_map(|(idx, srv)| {
                let (exact, score) = lookup.score_any(&[srv.name.as_str(), &srv.display_name])?;
                Some(((exact, score, Reverse(idx)), srv))
            })
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, srv)| srv)
    }

    /// Returns all sidebar channel entries matching the Quick Switcher query.
    #[must_use]
    pub(crate) fn filtered_switcher_entries(&self, raw_query: &str) -> Vec<&ChannelEntry> {
        let needle = raw_query.trim().trim_start_matches(['#', '@']);
        let mut lookup = LookupMatcher::new(needle);
        if lookup.is_empty() {
            return self.sidebar_entries().collect();
        }
        let mut ranked: Vec<(bool, u32, usize, &ChannelEntry)> = self
            .sidebar_entries()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let (exact, score) = lookup.score_any(&[&entry.label, &entry.channel.name])?;
                Some((exact, score, idx, entry))
            })
            .collect();
        ranked.sort_by_key(|&(exact, score, idx, _)| (Reverse(exact), Reverse(score), idx));
        ranked.into_iter().map(|(_, _, _, entry)| entry).collect()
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
        let themes = self.theme_registry.theme_names();
        let keymaps = self.keymap_registry.names();
        let ctx = crate::command::CompletionContext {
            channels: &channels,
            dm_users: &dm_users,
            categories: &categories,
            workspaces: &workspaces,
            themes: &themes,
            keymaps: &keymaps,
        };
        crate::command::complete_slash(&lines[0], &ctx)
    }

    /// Returns `true` when the main composer is in single-line `/command` completion mode
    /// (not editing an existing post and not escaped with `//`).
    #[must_use]
    pub(crate) fn is_slash_completion_mode(&self) -> bool {
        self.editing_post.is_none()
            && self.composer.lines().len() == 1
            && self
                .composer
                .lines()
                .first()
                .is_some_and(|line| line.starts_with('/') && !line.starts_with("//"))
    }

    /// Computes active slash-command or inline `@mention`/`:emoji:` completions for the main
    /// composer (including multi-line buffers and post-edit mode).
    #[must_use]
    pub(crate) fn composer_completions(&self) -> Vec<crate::command::SlashCompletion> {
        if self.is_slash_completion_mode() {
            self.slash_completions()
        } else {
            self.inline_completions_for(&self.composer, &self.inline_cycle, false)
        }
    }

    /// Computes active inline `@mention`/`:emoji:` completions for the open thread composer.
    #[must_use]
    pub(crate) fn thread_completions(&self) -> Vec<crate::command::SlashCompletion> {
        let Some(thread) = self.thread.as_deref() else {
            return Vec::new();
        };
        self.inline_completions_for(&thread.composer, &thread.inline_cycle, true)
    }

    fn inline_completions_for(
        &self,
        textarea: &TextArea<'_>,
        cycle: &InlineCycleState,
        in_thread: bool,
    ) -> Vec<crate::command::SlashCompletion> {
        let Some(token) = kerm_tui::active_inline_token(textarea, cycle) else {
            return Vec::new();
        };
        let mut author_ids: HashSet<Uuid> = self
            .stream
            .buffer
            .posts
            .iter()
            .map(|post| post.user_id)
            .collect();
        if in_thread && let Some(thread) = self.thread.as_deref() {
            author_ids.extend(thread.stream.buffer.posts.iter().map(|post| post.user_id));
        }
        if let Some(entry) = self.active_channel()
            && entry.channel.kind == ChannelType::Direct
            && let Some(peer_id) = dm_peer_id(&entry.channel.name, self.me.as_ref().map(|m| m.id))
        {
            author_ids.insert(peer_id);
        }
        crate::command::complete_inline_token(token, &self.users, &author_ids, &self.custom_emojis)
    }
}

struct LookupMatcher {
    matcher: FuzzyMatcher,
    query: FuzzyQuery,
    needle_lower: String,
}

impl LookupMatcher {
    fn new(needle: &str) -> Self {
        Self {
            matcher: FuzzyMatcher::new(),
            query: FuzzyQuery::new(needle),
            needle_lower: needle.to_lowercase(),
        }
    }

    const fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    fn score_any(&mut self, candidates: &[&str]) -> Option<(bool, u32)> {
        let score = self.matcher.score_any(candidates, &self.query)?;
        let exact = candidates
            .iter()
            .any(|c| !c.is_empty() && c.to_lowercase() == self.needle_lower);
        Some((exact, score))
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::{Channel, ChannelType, ChannelUnreadSummary};
    use kerm_tui::ThemePreset;
    use uuid::Uuid;

    use crate::state::{AppState, ChannelEntry};

    fn make_entry(id: u128, name: &str, label: &str) -> ChannelEntry {
        ChannelEntry {
            channel: Channel {
                id: Uuid::from_u128(id),
                team_id: Some(Uuid::from_u128(1)),
                kind: ChannelType::Public,
                display_name: label.to_owned(),
                name: name.to_owned(),
                header: None,
                purpose: None,
                last_post_at: 0,
                last_root_post_at: 0,
                total_msg_count: 0,
                total_msg_count_root: 0,
                creator_id: None,
            },
            unread: ChannelUnreadSummary::default(),
            label: label.to_owned(),
            peer_status: None,
            muted: false,
        }
    }

    fn state_with_channels(channels: &[(&str, &str)]) -> AppState {
        let mut state = AppState::new(ThemePreset::Charm);
        state.channel_entries = channels
            .iter()
            .enumerate()
            .map(|(idx, (name, label))| make_entry((idx + 10) as u128, name, label))
            .collect();
        state
    }

    #[test]
    fn switcher_fuzzy_matches_word_boundaries_and_multi_term_queries() {
        let state = state_with_channels(&[
            ("general", "General"),
            ("test-kompanion", "Test Kompanion"),
            ("ops-alerts", "Ops & Alerts"),
            ("attack-plan", "Attack Plan"),
        ]);

        let tk = state.filtered_switcher_entries("tk");
        assert_eq!(
            tk.first().map(|e| e.label.as_str()),
            Some("Test Kompanion"),
            "word-boundary match 'tk' should rank Test Kompanion first"
        );

        let multi = state.filtered_switcher_entries("ops alert");
        assert_eq!(multi.len(), 1);
        assert_eq!(multi[0].label, "Ops & Alerts");
    }

    #[test]
    fn channel_lookup_prefers_exact_match_over_longer_prefix() {
        let state = state_with_channels(&[("dev-ops", "dev-ops"), ("dev", "dev")]);

        let dev_id = state
            .sidebar_entries()
            .find(|e| e.channel.name == "dev")
            .map(|e| e.channel.id);
        assert_eq!(state.find_channel_by_query("dev"), dev_id);
        assert_eq!(state.find_channel_by_query("#dev"), dev_id);

        let switcher = state.filtered_switcher_entries("dev");
        assert_eq!(
            switcher.first().map(|e| e.channel.name.as_str()),
            Some("dev")
        );
    }
}
