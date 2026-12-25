//! Fuzzy channel/DM/workspace lookup, Quick Switcher filtering, and slash completions.

use std::collections::HashSet;

use kerm_chat_api::models::{channel::ChannelType, server::Server};
use kerm_chat_core::lookup;
use kerm_tui::InlineCycleState;
use ratatui_textarea::TextArea;
use uuid::Uuid;

use super::{AppState, dm_peer_id};

impl AppState {
    /// Finds the best matching channel in the active workspace (`#` optional, smart-case fuzzy).
    #[must_use]
    pub(crate) fn find_channel_by_query(&self, raw_query: &str) -> Option<Uuid> {
        lookup::find_channel_by_query(&self.channel_entries, raw_query)
    }

    /// Finds the best matching existing DM channel for a user (`@` optional, smart-case fuzzy).
    #[must_use]
    pub(crate) fn find_dm_by_user(&self, raw_query: &str) -> Option<Uuid> {
        let me_id = self.me.as_ref().map(|m| m.id);
        lookup::find_dm_by_user(&self.channel_entries, &self.users, me_id, raw_query)
    }

    /// Finds the best matching accessible workspace by subdomain or display name.
    #[must_use]
    pub(crate) fn find_server_by_query(&self, raw_query: &str) -> Option<&Server> {
        lookup::find_server_by_query(&self.servers, raw_query)
    }

    /// Computes inline slash-command autocomplete candidates for `textarea`.
    #[must_use]
    pub(crate) fn slash_completions_for(
        &self,
        textarea: &TextArea<'_>,
    ) -> Vec<crate::command::SlashCompletion> {
        let lines = textarea.lines();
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
            server_commands: &self.server_commands,
        };
        crate::command::complete_slash(&lines[0], &ctx)
    }

    /// Returns `true` when the target composer (`in_thread = false` for main, `true` for thread)
    /// is in single-line `/command` completion mode (not editing and not escaped with `//`).
    #[must_use]
    pub(crate) fn is_slash_completion_mode(&self, in_thread: bool) -> bool {
        if self.is_editing_in(in_thread) {
            return false;
        }
        let Some(textarea) = (if in_thread {
            self.thread.as_deref().map(|t| &t.composer)
        } else {
            Some(&self.composer)
        }) else {
            return false;
        };
        let lines = textarea.lines();
        lines.len() == 1 && lines[0].starts_with('/') && !lines[0].starts_with("//")
    }

    /// Computes active slash-command or inline `@mention`/`:emoji:`/`~channel` completions for the
    /// main (`in_thread = false`) or open thread (`in_thread = true`) composer.
    #[must_use]
    pub(crate) fn completions_for(&self, in_thread: bool) -> Vec<crate::command::SlashCompletion> {
        let Some((textarea, cycle)) = (if in_thread {
            self.thread
                .as_deref()
                .map(|t| (&t.composer, &t.inline_cycle))
        } else {
            Some((&self.composer, &self.inline_cycle))
        }) else {
            return Vec::new();
        };
        if self.is_slash_completion_mode(in_thread) {
            self.slash_completions_for(textarea)
        } else {
            self.inline_completions_for(textarea, cycle, in_thread)
        }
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
        if let Some(entry) = self.active_channel_entry()
            && entry.channel.kind == ChannelType::Direct
            && let Some(peer_id) = dm_peer_id(&entry.channel.name, self.me.as_ref().map(|m| m.id))
        {
            author_ids.insert(peer_id);
        }
        crate::command::complete_inline_token(
            token,
            &self.users,
            &author_ids,
            &self.custom_emojis,
            &self.channel_entries,
        )
    }
}
