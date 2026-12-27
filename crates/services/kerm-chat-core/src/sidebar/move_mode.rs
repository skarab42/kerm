//! Headless, UI-agnostic state machine for interactive sidebar Move/Reorder mode.
//!
//! Supports grabbing either a server-backed sidebar category (to reorder `category_order`) or a
//! channel (to reorder within a `Manual` category or move across compatible server-backed
//! categories), stepping up/down with live optimistic mutation, canceling with zero network calls,
//! and committing minimal server update payloads.

mod channel_step;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::models::channel::{
    CategorySorting, ChannelCategory, ChannelType, UpdateChannelCategoryRequest,
};
use uuid::Uuid;

use self::channel_step::{
    ChannelStepTarget, effective_category_sorting, find_channel_category, step_channel_position,
};
use super::{
    SECTION_MUTED, SECTION_UNREADS, category_section_meta, is_compatible_move_target,
    ordered_categories, plan_reorder_category,
};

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
        let server_backed = ordered_server_backed_categories(categories, category_order);
        let eligible_count = server_backed
            .iter()
            .filter(|c| visible_categories.is_none_or(|vis| vis.contains(&c.id)))
            .count();
        let is_eligible = server_backed.iter().any(|c| {
            c.id == category_id && visible_categories.is_none_or(|vis| vis.contains(&c.id))
        });
        if eligible_count < 2 || !is_eligible {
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
        if section_id == SECTION_UNREADS || section_id == SECTION_MUTED {
            return None;
        }
        let server_backed = ordered_server_backed_categories(categories, &[]);
        let current_cat = find_channel_category(&server_backed, channel_id, channel_type);
        let can_reorder_in_place = current_cat.is_some_and(|cat| {
            effective_category_sorting(cat) == CategorySorting::Manual
                && cat
                    .channel_ids
                    .iter()
                    .any(|&id| id != channel_id && visible_channel_ids.contains(&id))
        });
        let current_cat_id = current_cat.map(|c| c.id.as_str());
        let has_other_compatible = server_backed.iter().any(|cat| {
            is_compatible_move_target(cat, channel_type) && Some(cat.id.as_str()) != current_cat_id
        });
        if !can_reorder_in_place && !has_other_compatible {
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

fn normalized_category_order(cats: &[ChannelCategory], order: &[String]) -> Vec<String> {
    let ordered = ordered_categories(cats, order);
    ordered.into_iter().map(|c| c.id.clone()).collect()
}

fn ordered_server_backed_categories<'a>(
    categories: &'a [ChannelCategory],
    category_order: &[String],
) -> Vec<&'a ChannelCategory> {
    ordered_categories(categories, category_order)
        .into_iter()
        .filter(|cat| category_section_meta(cat).is_some())
        .collect()
}

fn step_category_order(
    category_id: &str,
    delta: isize,
    categories: &[ChannelCategory],
    category_order: &mut Vec<String>,
    visible_categories: Option<&HashSet<String>>,
) -> bool {
    let Some(visible) = visible_categories else {
        let Some(next_order) =
            plan_reorder_category(category_id, delta, categories, category_order)
        else {
            return false;
        };
        *category_order = next_order;
        return true;
    };
    if delta == 0 {
        return false;
    }
    let moving_up = delta < 0;
    let mut moved = false;
    for _ in 0..delta.unsigned_abs() {
        let mut order = normalized_category_order(categories, category_order);
        let Some(idx) = order.iter().position(|id| id == category_id) else {
            break;
        };
        let target_idx = if moving_up {
            (0..idx).rev().find(|&i| visible.contains(&order[i]))
        } else {
            ((idx + 1)..order.len()).find(|&i| visible.contains(&order[i]))
        };
        let Some(target_idx) = target_idx else {
            break;
        };
        let item = order.remove(idx);
        order.insert(target_idx, item);
        *category_order = order;
        moved = true;
    }
    moved
}
