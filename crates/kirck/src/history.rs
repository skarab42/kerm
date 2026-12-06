//! In-memory composer input history with draft preservation (`↑` / `↓`).

use std::collections::VecDeque;

const MAX_HISTORY_ENTRIES: usize = 100;

/// Session-scoped ring buffer of submitted composer inputs (commands and messages).
#[derive(Debug, Default)]
pub(crate) struct InputHistory {
    entries: VecDeque<String>,
    cursor: Option<usize>,
    draft: Option<String>,
}

impl InputHistory {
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

    /// Moves one step backward (older) in history, saving `current_text` on first step.
    pub(crate) fn older(&mut self, current_text: &str) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let next_idx = match self.cursor {
            None => {
                self.draft = Some(current_text.to_owned());
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(idx) => idx - 1,
        };
        self.cursor = Some(next_idx);
        self.entries.get(next_idx).cloned()
    }

    /// Moves one step forward (newer) in history, restoring the saved draft at the end.
    pub(crate) fn newer(&mut self) -> Option<String> {
        let idx = self.cursor?;
        if idx + 1 < self.entries.len() {
            let next_idx = idx + 1;
            self.cursor = Some(next_idx);
            self.entries.get(next_idx).cloned()
        } else {
            self.cursor = None;
            Some(self.draft.take().unwrap_or_default())
        }
    }

    /// Returns `true` when the user is currently stepping through past entries.
    #[must_use]
    pub(crate) const fn is_browsing(&self) -> bool {
        self.cursor.is_some()
    }

    /// Exits history browsing mode and discards any saved draft.
    pub(crate) fn reset_navigation(&mut self) {
        self.cursor = None;
        self.draft = None;
    }
}

#[cfg(test)]
mod tests {
    use super::InputHistory;

    #[test]
    fn recalls_older_and_newer_entries_and_restores_draft() {
        let mut history = InputHistory::default();
        history.push("/join general".to_owned());
        history.push("/theme tokyo".to_owned());
        history.push("/theme tokyo".to_owned()); // consecutive duplicate ignored

        assert_eq!(history.older("wip"), Some("/theme tokyo".to_owned()));
        assert!(history.is_browsing());
        assert_eq!(
            history.older("/theme tokyo"),
            Some("/join general".to_owned())
        );
        assert_eq!(history.older("/join general"), None);

        assert_eq!(history.newer(), Some("/theme tokyo".to_owned()));
        assert_eq!(history.newer(), Some("wip".to_owned()));
        assert!(!history.is_browsing());
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn caps_history_at_max_entries() {
        let mut history = InputHistory::default();
        for i in 0..120 {
            history.push(format!("/cmd {i}"));
        }
        let mut recalled = Vec::new();
        while let Some(entry) = history.older("") {
            recalled.push(entry);
        }
        assert_eq!(recalled.len(), 100);
        assert_eq!(recalled.first().map(String::as_str), Some("/cmd 119"));
        assert_eq!(recalled.last().map(String::as_str), Some("/cmd 20"));
    }
}
