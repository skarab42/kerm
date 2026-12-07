//! Workspace custom emoji model (`GET /api/v4/emoji`).

use serde::Deserialize;

/// Custom emoji registered on a kChat workspace.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CustomEmoji {
    /// Custom emoji identifier.
    pub id: String,
    /// Shortcode name without colons (e.g. `"partyparrot"`).
    pub name: String,
}
