//! Terminal-sanitized reaction picker candidate adapter over [`kerm_chat_core::reactions`].

use kerm_chat_api::models::emoji::CustomEmoji;
pub(crate) use kerm_chat_core::reactions::ReactionCandidate;
use kerm_tui::sanitize_terminal_text;

/// Delegates reaction candidate lookup to [`kerm_chat_core::reactions::filtered_reactions_for_post`]
/// and applies terminal cell-width sanitization to rendered glyphs.
#[must_use]
pub(crate) fn filtered_reactions_for_post(
    query: &str,
    active_codes: &[String],
    custom_emojis: &[CustomEmoji],
) -> Vec<ReactionCandidate> {
    kerm_chat_core::reactions::filtered_reactions_for_post(query, active_codes, custom_emojis)
        .into_iter()
        .map(|candidate| ReactionCandidate {
            shortcode: candidate.shortcode,
            glyph: sanitize_terminal_text(&candidate.glyph),
        })
        .collect()
}
