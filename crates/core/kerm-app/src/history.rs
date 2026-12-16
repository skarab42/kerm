//! Prefix-filtered composer input history with draft preservation (`↑` / `↓`)
//! and optional slash-command persistence.

use std::collections::{HashSet, VecDeque};

const MAX_HISTORY_ENTRIES: usize = 200;

/// Session-scoped ring buffer of submitted composer inputs (commands and messages).
#[derive(Debug, Default, Clone)]
pub struct InputHistory {
    entries: VecDeque<String>,
    cursor: Option<usize>,
    draft: Option<String>,
    prefix: Option<String>,
}

impl InputHistory {
    /// Seeds history from previously persisted slash-command entries (oldest first).
    #[must_use]
    pub fn from_entries(entries: Vec<String>) -> Self {
        let mut history = Self::default();
        for entry in entries {
            history.push(entry);
        }
        history
    }

    /// Records a submitted input, skipping empty lines and consecutive duplicates.
    pub fn push(&mut self, entry: String) {
        self.reset_navigation();
        if entry.trim().is_empty() {
            return;
        }
        if self.entries.back().is_some_and(|last| last == &entry) {
            return;
        }
        if self.entries.len() == MAX_HISTORY_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// Returns deduplicated slash-command entries (oldest → newest) safe to persist to disk.
    ///
    /// Plain chat messages and escaped `//...` messages are intentionally excluded.
    #[must_use]
    pub fn persistable_commands(&self) -> Vec<String> {
        self.persistable_commands_matching(kerm_core::is_persistable_slash_command)
    }

    /// Returns deduplicated slash-command entries (oldest → newest) matching `predicate` and
    /// safe to persist to disk.
    #[must_use]
    pub fn persistable_commands_matching(
        &self,
        mut predicate: impl FnMut(&str) -> bool,
    ) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for entry in self.entries.iter().rev() {
            let trimmed = entry.trim();
            if kerm_core::is_persistable_slash_command(trimmed)
                && predicate(trimmed)
                && seen.insert(trimmed)
            {
                out.push(trimmed.to_owned());
            }
        }
        out.reverse();
        out
    }

    /// Retains only history entries matching `predicate` and resets any active browsing state.
    pub fn retain(&mut self, mut predicate: impl FnMut(&str) -> bool) {
        self.reset_navigation();
        self.entries.retain(|entry| predicate(entry));
    }

    /// Moves one step backward (older) in history, filtering by the prefix typed before browsing.
    pub fn older(&mut self, current_text: &str) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let (start_idx, needle) = match self.cursor {
            None => {
                self.draft = Some(current_text.to_owned());
                self.prefix = Some(current_text.to_lowercase());
                (self.entries.len() - 1, current_text.to_lowercase())
            }
            Some(0) => return None,
            Some(idx) => (idx - 1, self.prefix.clone().unwrap_or_default()),
        };

        let found = (0..=start_idx)
            .rev()
            .find(|&idx| matches_prefix(&self.entries[idx], &needle));
        if let Some(next_idx) = found {
            self.cursor = Some(next_idx);
            return self.entries.get(next_idx).cloned();
        }
        if self.cursor.is_none() {
            self.draft = None;
            self.prefix = None;
        }
        None
    }

    /// Moves one step forward (newer) in filtered history, restoring the saved draft at the end.
    pub fn newer(&mut self) -> Option<String> {
        let idx = self.cursor?;
        let needle = self.prefix.as_deref().unwrap_or("");
        let found = ((idx + 1)..self.entries.len())
            .find(|&next_idx| matches_prefix(&self.entries[next_idx], needle));

        if let Some(next_idx) = found {
            self.cursor = Some(next_idx);
            self.entries.get(next_idx).cloned()
        } else {
            self.cursor = None;
            self.prefix = None;
            Some(self.draft.take().unwrap_or_default())
        }
    }

    /// Returns `true` when the user is currently stepping through past entries.
    #[must_use]
    pub const fn is_browsing(&self) -> bool {
        self.cursor.is_some()
    }

    /// Exits history browsing mode and discards any saved draft/prefix.
    pub fn reset_navigation(&mut self) {
        self.cursor = None;
        self.draft = None;
        self.prefix = None;
    }
}

fn matches_prefix(entry: &str, lower_prefix: &str) -> bool {
    lower_prefix.is_empty() || entry.to_lowercase().starts_with(lower_prefix)
}

#[cfg(test)]
mod tests {
    use super::{InputHistory, MAX_HISTORY_ENTRIES};

    #[test]
    fn recalls_older_and_newer_entries_and_restores_draft() {
        let mut history = InputHistory::default();
        history.push("first".to_owned());
        history.push("/theme tokyo".to_owned());
        history.push("/theme tokyo".to_owned()); // consecutive duplicate ignored

        assert_eq!(history.older("wip"), None);
        assert!(!history.is_browsing());

        assert_eq!(history.older(""), Some("/theme tokyo".to_owned()));
        assert_eq!(history.older(""), Some("first".to_owned()));
        assert_eq!(history.older(""), None);
        assert_eq!(history.newer(), Some("/theme tokyo".to_owned()));
        assert_eq!(history.newer(), Some(String::new()));
        assert!(!history.is_browsing());
    }

    #[test]
    fn filters_history_by_typed_prefix_and_restores_draft() {
        let mut history = InputHistory::from_entries(vec![
            "/theme charm".to_owned(),
            "hello world".to_owned(),
            "/theme tokyo".to_owned(),
        ]);

        assert_eq!(history.older("/th"), Some("/theme tokyo".to_owned()));
        assert_eq!(
            history.older("/theme tokyo"),
            Some("/theme charm".to_owned())
        );
        assert_eq!(history.older("/theme charm"), None);
        assert_eq!(history.newer(), Some("/theme tokyo".to_owned()));
        assert_eq!(history.newer(), Some("/th".to_owned()));
    }

    #[test]
    fn persistable_commands_excludes_messages_and_deduplicates() {
        let history = InputHistory::from_entries(vec![
            "/theme charm".to_owned(),
            "plain message".to_owned(),
            "//escaped".to_owned(),
            "/cmd\nline2".to_owned(),
            "/cmd\rline2".to_owned(),
            "/help".to_owned(),
            "/theme charm".to_owned(),
        ]);
        assert_eq!(
            history.persistable_commands(),
            vec!["/help".to_owned(), "/theme charm".to_owned()]
        );
    }

    #[test]
    fn retain_filters_entries_and_resets_browsing() {
        let mut history = InputHistory::from_entries(vec![
            "/theme charm".to_owned(),
            "secret message".to_owned(),
            "/me secret action".to_owned(),
            "/status away".to_owned(),
        ]);
        let _ = history.older("");
        assert!(history.is_browsing());

        history.retain(|entry| entry.starts_with("/theme") || entry.starts_with("/status"));
        assert!(!history.is_browsing());
        assert_eq!(history.older(""), Some("/status away".to_owned()));
        assert_eq!(history.older(""), Some("/theme charm".to_owned()));
        assert_eq!(history.older(""), None);
    }

    #[test]
    fn caps_history_at_max_entries() {
        let mut history = InputHistory::default();
        for idx in 0..(MAX_HISTORY_ENTRIES + 25) {
            history.push(format!("msg-{idx}"));
        }
        let mut count = 0;
        while history.older("").is_some() {
            count += 1;
        }
        assert_eq!(count, MAX_HISTORY_ENTRIES);
    }
}
