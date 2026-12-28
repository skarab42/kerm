//! UI-agnostic, locale-agnostic post edit history eligibility, revision normalization,
//! restore eligibility, and inline diff computation helpers.

#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::models::{channel::Channel, post::Post};
use similar::{ChangeTag, TextDiff};
use uuid::Uuid;

use crate::messages::is_deleted_post;

/// Reason why a post's edit history cannot be inspected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditHistoryBlockReason {
    /// Ephemeral (only-visible-to-you) posts have no persisted edit history.
    EphemeralPost,
    /// System notices (`system_*`) cannot be edited and have no edit history.
    SystemPost,
    /// Soft-deleted posts (`delete_at > 0`) cannot be inspected for edit history.
    DeletedPost,
    /// Post has never been edited (`edit_at` is `None` or `0`).
    NotEdited,
}

/// Outcome of checking whether a post's edit history may be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditHistoryEligibility {
    /// Post has persisted edit history that can be fetched.
    Allowed {
        /// Target post UUID.
        post_id: Uuid,
        /// Channel UUID containing the post.
        channel_id: Uuid,
    },
    /// Post edit history cannot be opened for the given reason.
    Blocked(EditHistoryBlockReason),
}

/// Normalized entry in a post's edit history (ordered newest-first).
#[derive(Debug, Clone)]
pub struct PostRevision {
    /// Revision UUID (passed as `version_id` to `restore_post_version`).
    pub id: Uuid,
    /// 1-based chronological version number (`1` = original, `N` = latest/current).
    pub version_number: usize,
    /// Whether this entry represents the current live revision of the post.
    pub is_current: bool,
    /// Effective revision timestamp in Unix milliseconds (`edit_at` if `> 0`, else `create_at`).
    pub timestamp_ms: u64,
    /// Message body of this revision.
    pub message: String,
    /// Full post payload preserved for metadata, author, or fallback inspection.
    pub post: Post,
}

/// Line-level diff classification between two revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTag {
    /// Unchanged line present in both revisions.
    Equal,
    /// Line removed from the previous revision.
    Delete,
    /// Line inserted in the selected revision.
    Insert,
}

/// Inline text segment inside a [`DiffLine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSpan {
    /// Segment text (trailing line endings stripped).
    pub text: String,
    /// Whether this segment changed inline within a modified line.
    pub emphasized: bool,
}

/// Single diff line with optional inline emphasis spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// Line-level diff tag.
    pub tag: DiffTag,
    /// Ordered inline segments composing this line.
    pub spans: Vec<DiffSpan>,
}

/// Structured line + inline diff between a previous revision and a selected revision.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionDiff {
    /// Ordered diff lines.
    pub lines: Vec<DiffLine>,
    /// Number of inserted lines.
    pub additions: usize,
    /// Number of deleted lines.
    pub deletions: usize,
}

/// Checks whether `post` is eligible to open the Edit History panel.
#[must_use]
pub fn check_edit_history_eligibility(post: &Post) -> EditHistoryEligibility {
    if post.is_ephemeral() {
        return EditHistoryEligibility::Blocked(EditHistoryBlockReason::EphemeralPost);
    }
    if post.is_system() {
        return EditHistoryEligibility::Blocked(EditHistoryBlockReason::SystemPost);
    }
    if is_deleted_post(post) {
        return EditHistoryEligibility::Blocked(EditHistoryBlockReason::DeletedPost);
    }
    if post.edit_at.is_none_or(|ts| ts == 0) {
        return EditHistoryEligibility::Blocked(EditHistoryBlockReason::NotEdited);
    }
    EditHistoryEligibility::Allowed {
        post_id: post.id,
        channel_id: post.channel_id,
    }
}

/// Checks whether `revision` may be restored from the client UI.
///
/// Restoring is permitted only for non-current revisions outside preview mode in a
/// non-archived channel. Author permissions are intentionally NOT checked client-side
/// so channel/team admins with server-side edit permissions can still restore (the
/// server enforces `403 Forbidden`).
#[must_use]
pub fn can_restore_revision(
    revision: &PostRevision,
    channel: Option<&Channel>,
    is_preview_mode: bool,
) -> bool {
    !revision.is_current && !is_preview_mode && !channel.is_some_and(Channel::is_archived)
}

fn revision_timestamp_ms(post: &Post) -> u64 {
    post.edit_at.filter(|&ts| ts > 0).unwrap_or(post.create_at)
}

/// Deduplicates, sorts newest-first, and numbers raw edit-history revisions for `target_post_id`.
///
/// - Deduplicates by `post.id`, keeping the first occurrence.
/// - Orders `target_post_id` first, then descending by effective timestamp (`edit_at` if `> 0`,
///   else `create_at`), tie-breaking by `create_at` descending and `id` descending.
/// - Assigns `version_number` from `N` (newest/current) down to `1` (oldest/original).
/// - Marks `is_current` on the `target_post_id` entry when present, or index `0` otherwise.
#[must_use]
pub fn normalize_edit_history(target_post_id: Uuid, raw: Vec<Post>) -> Vec<PostRevision> {
    if raw.is_empty() {
        return Vec::new();
    }

    let mut seen = HashSet::with_capacity(raw.len());
    let mut unique: Vec<Post> = raw
        .into_iter()
        .filter(|post| seen.insert(post.id))
        .collect();

    unique.sort_by(|a, b| {
        let a_is_target = a.id == target_post_id;
        let b_is_target = b.id == target_post_id;
        b_is_target
            .cmp(&a_is_target)
            .then_with(|| revision_timestamp_ms(b).cmp(&revision_timestamp_ms(a)))
            .then_with(|| b.create_at.cmp(&a.create_at))
            .then_with(|| b.id.cmp(&a.id))
    });

    let has_target = unique.iter().any(|post| post.id == target_post_id);
    let total = unique.len();

    unique
        .into_iter()
        .enumerate()
        .map(|(idx, post)| {
            let timestamp_ms = revision_timestamp_ms(&post);
            let is_current = if has_target {
                post.id == target_post_id
            } else {
                idx == 0
            };
            let id = post.id;
            let message = post.message.clone();
            PostRevision {
                id,
                version_number: total - idx,
                is_current,
                timestamp_ms,
                message,
                post,
            }
        })
        .collect()
}

/// Returns the chronological predecessor of `revisions[selected_idx]`.
///
/// Because `revisions` is ordered newest-first, the predecessor is at `selected_idx + 1`,
/// returning `None` for the oldest (`v1`) revision or an out-of-bounds index.
#[must_use]
pub fn previous_revision(revisions: &[PostRevision], selected_idx: usize) -> Option<&PostRevision> {
    selected_idx
        .checked_add(1)
        .and_then(|idx| revisions.get(idx))
}

fn strip_trailing_byte(spans: &mut Vec<DiffSpan>, target: char) -> bool {
    while let Some(last) = spans.last_mut() {
        if let Some(stripped) = last.text.strip_suffix(target) {
            let new_len = stripped.len();
            last.text.truncate(new_len);
            if last.text.is_empty() {
                spans.pop();
            }
            return true;
        }
        if last.text.is_empty() {
            spans.pop();
        } else {
            return false;
        }
    }
    false
}

fn strip_trailing_line_ending(spans: &mut Vec<DiffSpan>) {
    if strip_trailing_byte(spans, '\n') {
        let _ = strip_trailing_byte(spans, '\r');
    }
}

/// Computes a line- and inline-level diff from `previous` to `selected`.
#[must_use]
pub fn compute_revision_diff(previous: &str, selected: &str) -> RevisionDiff {
    let diff = TextDiff::from_lines(previous, selected);
    let mut lines = Vec::new();
    let mut additions = 0_usize;
    let mut deletions = 0_usize;

    for op in diff.ops() {
        for change in diff.iter_inline_changes(op) {
            let tag = match change.tag() {
                ChangeTag::Equal => DiffTag::Equal,
                ChangeTag::Delete => {
                    deletions += 1;
                    DiffTag::Delete
                }
                ChangeTag::Insert => {
                    additions += 1;
                    DiffTag::Insert
                }
            };
            let mut spans: Vec<DiffSpan> = change
                .iter_strings_lossy()
                .filter(|(_, text)| !text.is_empty())
                .map(|(emphasized, text)| DiffSpan {
                    text: text.into_owned(),
                    emphasized,
                })
                .collect();
            strip_trailing_line_ending(&mut spans);
            lines.push(DiffLine { tag, spans });
        }
    }

    RevisionDiff {
        lines,
        additions,
        deletions,
    }
}
