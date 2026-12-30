//! Headless, UI-agnostic state machine for interactive sidebar Move/Reorder mode.
//!
//! Supports grabbing either a server-backed sidebar category (to reorder `category_order`) or a
//! channel (to reorder within a `Manual` category or move across compatible server-backed
//! categories), stepping up/down with live optimistic mutation, canceling with zero network calls,
//! and committing minimal server update payloads.

mod category_step;
mod channel_step;
mod drop;
#[cfg(test)]
mod tests;

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::models::channel::{
    CategorySorting, ChannelCategory, ChannelType, UpdateChannelCategoryRequest,
};
use uuid::Uuid;

pub use self::drop::{
    ChannelDropSource, ChannelDropTarget, SidebarDropPlacement, apply_category_drop,
    apply_channel_drop, can_drop_category, can_drop_channel,
};
use self::{
    category_step::{normalized_category_order, step_category_order},
    channel_step::{
        ChannelStepTarget, effective_category_sorting, find_channel_category_in_slice,
        is_server_backed_category, step_channel_position,
    },
};
use super::{SECTION_MUTED, SECTION_UNREADS, is_compatible_move_target};

/// Returns `true` when `category_id` is a visible server-backed category and at least one other
/// visible server-backed category exists to reorder against.
#[must_use]
pub fn can_move_category<S: BuildHasher>(
    category_id: &str,
    categories: &[ChannelCategory],
    visible_categories: Option<&HashSet<String, S>>,
) -> bool {
    let mut eligible_count = 0usize;
    let mut target_eligible = false;
    for cat in categories {
        if is_server_backed_category(cat)
            && visible_categories.is_none_or(|vis| vis.contains(&cat.id))
        {
            eligible_count += 1;
            if cat.id == category_id {
                target_eligible = true;
            }
            if eligible_count >= 2 && target_eligible {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when `channel_id` is eligible to enter interactive Move/Reorder mode.
///
/// Returns `false` when rendered inside a virtual section (`unreads`/`muted`) or when the channel
/// neither has a visible sibling inside a `Manual`-sorted category nor has at least one other
/// compatible server-backed category to move into.
#[must_use]
pub fn can_move_channel<S: BuildHasher>(
    channel_id: Uuid,
    channel_type: ChannelType,
    section_id: &str,
    categories: &[ChannelCategory],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    if section_id == SECTION_UNREADS || section_id == SECTION_MUTED {
        return false;
    }
    let current_cat = find_channel_category_in_slice(categories, channel_id, channel_type);
    let can_reorder_in_place = current_cat.is_some_and(|cat| {
        effective_category_sorting(cat) == CategorySorting::Manual
            && cat
                .channel_ids
                .iter()
                .any(|&id| id != channel_id && visible_channel_ids.contains(&id))
    });
    if can_reorder_in_place {
        return true;
    }
    let current_cat_id = current_cat.map(|c| c.id.as_str());
    categories.iter().any(|cat| {
        is_server_backed_category(cat)
            && is_compatible_move_target(cat, channel_type)
            && Some(cat.id.as_str()) != current_cat_id
    })
}

/// Item currently grabbed in interactive sidebar Move/Reorder mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarMoveTarget {
    /// Moving a server-backed sidebar category within `category_order`.
    Category {
        /// Server category ID (`ChannelCategory::id`).
        category_id: String,
    },
    /// Moving or reordering a channel across or within server-backed categories.
    Channel {
        /// Channel UUID.
        channel_id: Uuid,
        /// Channel type (`Public`, `Private`, `Direct`, `Group`).
        channel_type: ChannelType,
    },
}

/// Pre-move state snapshot captured when a [`SidebarMoveSession`] starts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MoveSnapshot {
    CategoryOrder(Vec<String>),
    Categories(Vec<ChannelCategory>),
}

/// Currently rendered sidebar item IDs used to skip hidden rows while stepping.
#[derive(Debug, Clone, Copy)]
pub struct SidebarMoveVisibility<'a> {
    /// Channel UUIDs currently visible in the sidebar (used to skip stale or hidden siblings
    /// when reordering inside a `Manual` category).
    pub channels: &'a HashSet<Uuid>,
    /// Server category IDs currently rendered as sidebar headers (used to skip hidden empty
    /// standard categories when reordering categories). When `None`, every server-backed
    /// category is treated as visible.
    pub categories: Option<&'a HashSet<String>>,
}

/// Active interactive sidebar Move/Reorder session with a pre-move rollback snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarMoveSession {
    target: SidebarMoveTarget,
    snapshot: MoveSnapshot,
}

/// Server mutation payload produced when committing a [`SidebarMoveSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarMoveCommit {
    /// Reordered category display order (`PUT .../channels/categories/order`).
    CategoryOrder {
        /// Final normalized category ID order to send to the server.
        order: Vec<String>,
        /// Pre-move category ID order to restore if the API request fails.
        rollback_order: Vec<String>,
    },
    /// Updated category memberships/orders (`PUT .../channels/categories`).
    Categories {
        /// Minimal update requests for every category whose `channel_ids` changed.
        requests: Vec<UpdateChannelCategoryRequest>,
        /// Pre-move categories snapshot to restore if the API request fails.
        rollback_categories: Vec<ChannelCategory>,
    },
}

impl SidebarMoveSession {
    /// Starts a category Move/Reorder session for `category_id`, capturing the normalized
    /// pre-move `category_order`.
    ///
    /// Returns `None` if `category_id` is not a supported server-backed category (`favorites`,
    /// `channels`, `direct_messages`, `custom`) or if fewer than 2 visible server-backed
    /// categories exist.
    #[must_use]
    pub fn start_category(
        category_id: &str,
        categories: &[ChannelCategory],
        category_order: &[String],
        visible_categories: Option<&HashSet<String>>,
    ) -> Option<Self> {
        if !can_move_category(category_id, categories, visible_categories) {
            return None;
        }
        let original_order = normalized_category_order(categories, category_order);
        Some(Self {
            target: SidebarMoveTarget::Category {
                category_id: category_id.to_owned(),
            },
            snapshot: MoveSnapshot::CategoryOrder(original_order),
        })
    }

    /// Starts a channel Move/Reorder session for `channel_id`, capturing a full pre-move
    /// `categories` snapshot.
    ///
    /// Returns `None` when the channel is rendered inside a virtual section (`unreads`/`muted`)
    /// or when it neither has a visible sibling in a `Manual`-sorted category nor has at least one
    /// other compatible server-backed category to move into.
    #[must_use]
    pub fn start_channel(
        channel_id: Uuid,
        channel_type: ChannelType,
        section_id: &str,
        categories: &[ChannelCategory],
        visible_channel_ids: &HashSet<Uuid>,
    ) -> Option<Self> {
        if !can_move_channel(
            channel_id,
            channel_type,
            section_id,
            categories,
            visible_channel_ids,
        ) {
            return None;
        }
        Some(Self {
            target: SidebarMoveTarget::Channel {
                channel_id,
                channel_type,
            },
            snapshot: MoveSnapshot::Categories(categories.to_vec()),
        })
    }

    /// Returns the grabbed item target for this session.
    #[must_use]
    pub const fn target(&self) -> &SidebarMoveTarget {
        &self.target
    }

    /// Steps the grabbed item by `delta` (`-1` up, `+1` down), mutating `categories` or
    /// `category_order` optimistically in place.
    ///
    /// Returns `true` when the item's position changed.
    pub fn step(
        &self,
        delta: isize,
        categories: &mut [ChannelCategory],
        category_order: &mut Vec<String>,
        visibility: SidebarMoveVisibility<'_>,
    ) -> bool {
        match &self.target {
            SidebarMoveTarget::Category { category_id } => step_category_order(
                category_id,
                delta,
                categories,
                category_order,
                visibility.categories,
            ),
            SidebarMoveTarget::Channel {
                channel_id,
                channel_type,
            } => {
                let target = ChannelStepTarget {
                    channel_id: *channel_id,
                    channel_type: *channel_type,
                };
                step_channel_position(
                    &target,
                    delta,
                    categories,
                    category_order,
                    visibility.channels,
                )
            }
        }
    }

    /// Commits the session, returning `None` if the item ended up in its original position or
    /// `Some(SidebarMoveCommit)` containing the minimal server update payload and rollback state.
    #[must_use]
    pub fn commit(
        self,
        current_categories: &[ChannelCategory],
        current_order: &[String],
        user_id: Uuid,
        team_id: Uuid,
    ) -> Option<SidebarMoveCommit> {
        match self.snapshot {
            MoveSnapshot::CategoryOrder(rollback_order) => {
                let order = normalized_category_order(current_categories, current_order);
                (order != rollback_order).then_some(SidebarMoveCommit::CategoryOrder {
                    order,
                    rollback_order,
                })
            }
            MoveSnapshot::Categories(rollback_categories) => {
                let requests: Vec<UpdateChannelCategoryRequest> = current_categories
                    .iter()
                    .filter(|cat| {
                        rollback_categories
                            .iter()
                            .find(|orig| orig.id == cat.id)
                            .is_none_or(|orig| orig.channel_ids != cat.channel_ids)
                    })
                    .map(|cat| cat.to_update_request(user_id, team_id, None, None))
                    .collect();
                (!requests.is_empty()).then_some(SidebarMoveCommit::Categories {
                    requests,
                    rollback_categories,
                })
            }
        }
    }

    /// Cancels the session and restores the exact pre-move `categories` or `category_order`.
    pub fn cancel(self, categories: &mut Vec<ChannelCategory>, category_order: &mut Vec<String>) {
        match self.snapshot {
            MoveSnapshot::CategoryOrder(original_order) => *category_order = original_order,
            MoveSnapshot::Categories(original_categories) => *categories = original_categories,
        }
    }
}
