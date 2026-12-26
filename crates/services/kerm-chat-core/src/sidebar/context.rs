//! UI-agnostic sidebar row context resolution and contextual action lists.

mod actions;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::models::channel::{ChannelCategory, ChannelType};
use uuid::Uuid;

pub use self::actions::{SidebarMenuAction, available_sidebar_actions};
use super::{SidebarMoveSession, category_matches_section_id, is_channel_favorited};
use crate::domain::SidebarRow;

/// Semantic context of the currently highlighted [`SidebarRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarRowContext {
    /// A channel or direct message row.
    Channel {
        /// Channel identifier.
        id: Uuid,
        /// Channel type (`Public`, `Private`, `Direct`, `Group`).
        kind: ChannelType,
        /// `true` when the channel belongs to the `favorites` category.
        favorited: bool,
        /// `true` when the channel (or its parent category) is muted.
        muted: bool,
        /// `true` when the channel can enter interactive Move/Reorder mode.
        can_move_reorder: bool,
    },
    /// A user-defined custom sidebar category header.
    CustomCategory {
        /// Server category ID (`ChannelCategory::id`).
        id: String,
        /// `true` when the category is muted.
        muted: bool,
        /// `true` when the category can enter interactive Move/Reorder mode.
        can_reorder: bool,
    },
    /// A built-in server-backed category header (`favorites`, `channels`, `direct_messages`).
    StandardCategory {
        /// Server category ID (`ChannelCategory::id`).
        id: String,
        /// `true` when the category can enter interactive Move/Reorder mode.
        can_reorder: bool,
    },
    /// A virtual or unbacked sidebar section header (`unreads`, `muted`, etc.).
    VirtualSection {
        /// Stable sidebar section identifier.
        section_id: String,
    },
    /// Dedicated Threads view entry row.
    ThreadsView,
    /// Dedicated Drafts & Scheduled view entry row.
    DraftsView,
    /// Progressive pagination `Show more` control row.
    ShowMore {
        /// Stable section identifier owning this control row.
        section_id: String,
    },
}

/// Collects the channel UUIDs currently rendered in `rows`.
#[must_use]
pub fn visible_sidebar_channel_ids(rows: &[SidebarRow]) -> HashSet<Uuid> {
    rows.iter()
        .filter_map(|row| match row {
            SidebarRow::Channel(entry) => Some(entry.channel.id),
            _ => None,
        })
        .collect()
}

/// Collects the server category IDs currently rendered as headers in `rows`.
#[must_use]
pub fn visible_sidebar_category_ids(
    rows: &[SidebarRow],
    categories: &[ChannelCategory],
) -> HashSet<String> {
    rows.iter()
        .filter_map(|row| match row {
            SidebarRow::Header(header) => categories
                .iter()
                .find(|cat| category_matches_section_id(cat, &header.id))
                .map(|cat| cat.id.clone()),
            _ => None,
        })
        .collect()
}

/// Returns the parent section ID for `rows[selected_row]` by scanning backwards to the nearest
/// [`SidebarRow::Header`].
#[must_use]
pub fn parent_section_id_for_row(rows: &[SidebarRow], selected_row: usize) -> Option<&str> {
    (0..=selected_row.min(rows.len().saturating_sub(1)))
        .rev()
        .find_map(|idx| match rows.get(idx)? {
            SidebarRow::Header(header) => Some(header.id.as_str()),
            _ => None,
        })
}

/// Resolves the semantic [`SidebarRowContext`] for `rows[selected_row]`.
///
/// Reuses [`category_matches_section_id`], [`is_channel_favorited`], and
/// [`SidebarMoveSession`] eligibility checks so favorite state and Move/Reorder eligibility stay
/// consistent with mutation planners.
#[must_use]
pub fn resolve_sidebar_row_context(
    rows: &[SidebarRow],
    selected_row: usize,
    categories: &[ChannelCategory],
    category_order: &[String],
) -> Option<SidebarRowContext> {
    match rows.get(selected_row)? {
        SidebarRow::Channel(entry) => {
            let section_id = parent_section_id_for_row(rows, selected_row).unwrap_or_default();
            let visible_channels = visible_sidebar_channel_ids(rows);
            let can_move_reorder = SidebarMoveSession::start_channel(
                entry.channel.id,
                entry.channel.kind,
                section_id,
                categories,
                &visible_channels,
            )
            .is_some();
            Some(SidebarRowContext::Channel {
                id: entry.channel.id,
                kind: entry.channel.kind,
                favorited: is_channel_favorited(entry.channel.id, categories),
                muted: entry.muted,
                can_move_reorder,
            })
        }
        SidebarRow::Header(header) => {
            let visible_categories = visible_sidebar_category_ids(rows, categories);
            Some(resolve_header_context(
                &header.id,
                categories,
                category_order,
                &visible_categories,
            ))
        }
        SidebarRow::ThreadsView => Some(SidebarRowContext::ThreadsView),
        SidebarRow::DraftsView => Some(SidebarRowContext::DraftsView),
        SidebarRow::ShowMore { section_id, .. } => Some(SidebarRowContext::ShowMore {
            section_id: section_id.clone(),
        }),
    }
}

fn resolve_header_context(
    section_id: &str,
    categories: &[ChannelCategory],
    category_order: &[String],
    visible_categories: &HashSet<String>,
) -> SidebarRowContext {
    let Some(cat) = categories
        .iter()
        .find(|cat| category_matches_section_id(cat, section_id))
    else {
        return SidebarRowContext::VirtualSection {
            section_id: section_id.to_owned(),
        };
    };
    let can_reorder = SidebarMoveSession::start_category(
        &cat.id,
        categories,
        category_order,
        Some(visible_categories),
    )
    .is_some();
    if cat.kind == "custom" {
        SidebarRowContext::CustomCategory {
            id: cat.id.clone(),
            muted: cat.muted,
            can_reorder,
        }
    } else {
        SidebarRowContext::StandardCategory {
            id: cat.id.clone(),
            can_reorder,
        }
    }
}
