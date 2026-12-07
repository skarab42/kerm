//! Prefix-filtered composer input history with draft preservation (`↑` / `↓`)
//! and optional slash-command persistence.

use std::collections::VecDeque;

const MAX_HISTORY_ENTRIES: usize = 200;

/// Session-scoped ring buffer of submitted composer inputs (commands and messages).
#[derive(Debug, Default)]
pub(crate) struct InputHistory {
    entries: VecDeque<String>,
    cursor: Option<usize>,
    draft: Option<String>,
    prefix: Option<String>,
}

impl InputHistory {
    /// Seeds history from previously persisted slash-command entries (oldest first).
    #[must_use]
    pub(crate) fn from_entries(entries: Vec<String>) -> Self {
        let mut history = Self::default();
        for entry in entries {
            history.push(entry);
        }
        history
    }

    /// Records a submitted input, skipping empty lines and consecutive duplicates.
    pub(crate) fn push(&mut self, entry: String) {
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
    pub(crate) fn persistable_commands(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for entry in self.entries.iter().rev() {
            let trimmed = entry.trim();
            if trimmed.starts_with('/')
                && !trimmed.starts_with("//")
                && !trimmed.contains('\n')
                && seen.insert(trimmed)
            {
                out.push(trimmed.to_owned());
            }
        }
        out.reverse();
        out
    }

    /// Moves one step backward (older) in history, filtering by the prefix typed before browsing.
    pub(crate) fn older(&mut self, current_text: &str) -> Option<String> {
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
    pub(crate) fn newer(&mut self) -> Option<String> {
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
    pub(crate) const fn is_browsing(&self) -> bool {
        self.cursor.is_some()
    }

    /// Exits history browsing mode and discards any saved draft/prefix.
    pub(crate) fn reset_navigation(&mut self) {
        self.cursor = None;
        self.draft = None;
        self.prefix = None;
    }
}

fn matches_prefix(entry: &str, needle_lower: &str) -> bool {
    needle_lower.is_empty() || entry.to_lowercase().starts_with(needle_lower)
}

#[cfg(test)]
mod tests {
    use super::{InputHistory, MAX_HISTORY_ENTRIES};

    #[test]
    fn recalls_older_and_newer_entries_and_restores_draft() {
        let mut history = InputHistory::default();
        history.push("/join general".to_owned());
        history.push("/theme tokyo".to_owned());
        history.push("/theme tokyo".to_owned()); // consecutive duplicate ignored

        assert_eq!(history.older(""), Some("/theme tokyo".to_owned()));
        assert!(history.is_browsing());
        assert_eq!(
            history.older("/theme tokyo"),
            Some("/join general".to_owned())
        );
        assert_eq!(history.older("/join general"), None);

        assert_eq!(history.newer(), Some("/theme tokyo".to_owned()));
        assert_eq!(history.newer(), Some(String::new()));
        assert!(!history.is_browsing());
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn filters_history_by_typed_prefix_and_restores_draft() {
        let mut history = InputHistory::default();
        history.push("/theme charm".to_owned());
        history.push("hello world".to_owned());
        history.push("/theme tokyo".to_owned());
        history.push("/join dev".to_owned());

        assert_eq!(history.older("/th"), Some("/theme tokyo".to_owned()));
        assert_eq!(
            history.older("/theme tokyo"),
            Some("/theme charm".to_owned())
        );
        assert_eq!(history.older("/theme charm"), None);
        assert_eq!(history.newer(), Some("/theme tokyo".to_owned()));
        assert_eq!(history.newer(), Some("/th".to_owned()));
        assert!(!history.is_browsing());
    }

    #[test]
    fn persistable_commands_excludes_messages_and_deduplicates() {
        let mut history = InputHistory::default();
        history.push("/theme charm".to_owned());
        history.push("secret chat message".to_owned());
        history.push("//escaped slash".to_owned());
        history.push("/join dev".to_owned());
        history.push("/theme charm".to_owned());

        assert_eq!(
            history.persistable_commands(),
            vec!["/join dev".to_owned(), "/theme charm".to_owned()]
        );
    }

    #[test]
    fn caps_history_at_max_entries() {
        let mut history = InputHistory::default();
        for i in 0..(MAX_HISTORY_ENTRIES + 20) {
            history.push(format!("/cmd {i}"));
        }
        let mut recalled = Vec::new();
        while let Some(entry) = history.older("") {
            recalled.push(entry);
        }
        assert_eq!(recalled.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(recalled.first().map(String::as_str), Some("/cmd 219"));
        assert_eq!(recalled.last().map(String::as_str), Some("/cmd 20"));
    }
}
