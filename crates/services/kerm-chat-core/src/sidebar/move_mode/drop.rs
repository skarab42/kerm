//! Headless, UI-agnostic direct-drop placement validation and mutation primitives for sidebar
//! categories and channels.

#[cfg(test)]
mod tests;

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory, ChannelType};
use uuid::Uuid;

use super::{
    category_step::normalized_category_order,
    channel_step::{
        effective_category_sorting, find_channel_category_in_slice, is_server_backed_category,
    },
};
use crate::sidebar::{SECTION_MUTED, SECTION_UNREADS, is_compatible_move_target};

/// Where a dragged sidebar item should be placed relative to a drop target row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarDropPlacement {
    /// Insert directly before the target row.
    Before,
    /// Insert directly after the target row.
    After,
    /// Drop into the target category container (header drop).
    IntoCategory,
}

/// Borrowed coordinates describing a channel being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDropSource<'a> {
    /// Channel UUID being dragged.
    pub channel_id: Uuid,
    /// Channel type (`Public`, `Private`, `Direct`, `Group`).
    pub channel_type: ChannelType,
    /// Sidebar section ID where the dragged channel is currently rendered.
    pub section_id: &'a str,
}

/// Borrowed coordinates describing the destination of a channel drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDropTarget<'a> {
    /// Destination server category ID (`ChannelCategory::id`).
    pub category_id: &'a str,
    /// Optional anchor channel UUID when dropping `Before`/`After` a channel row.
    pub channel_id: Option<Uuid>,
    /// Placement relative to `channel_id` or the destination category.
    pub placement: SidebarDropPlacement,
}

/// Returns `true` when `source_category_id` can be dropped `Before` or `After`
/// `target_category_id`.
///
/// Rejects `IntoCategory` placement, self-drops, non-server-backed categories, and categories
/// excluded by `visible_categories`.
#[must_use]
pub fn can_drop_category<S: BuildHasher>(
    source_category_id: &str,
    target_category_id: &str,
    placement: SidebarDropPlacement,
    categories: &[ChannelCategory],
    visible_categories: Option<&HashSet<String, S>>,
) -> bool {
    if placement == SidebarDropPlacement::IntoCategory || source_category_id == target_category_id {
        return false;
    }
    let is_eligible = |id: &str| {
        categories.iter().any(|cat| {
            cat.id == id
                && is_server_backed_category(cat)
                && visible_categories.is_none_or(|vis| vis.contains(&cat.id))
        })
    };
    is_eligible(source_category_id) && is_eligible(target_category_id)
}

/// Applies a direct category drop (`Before`/`After`) to `category_order` in place, returning
/// `true` iff the normalized order changed.
pub fn apply_category_drop(
    source_category_id: &str,
    target_category_id: &str,
    placement: SidebarDropPlacement,
    categories: &[ChannelCategory],
    category_order: &mut Vec<String>,
) -> bool {
    if !can_drop_category(
        source_category_id,
        target_category_id,
        placement,
        categories,
        None::<&HashSet<String>>,
    ) {
        return false;
    }
    let before_order = normalized_category_order(categories, category_order);
    let mut next_order = before_order.clone();
    let Some(src_idx) = next_order.iter().position(|id| id == source_category_id) else {
        return false;
    };
    let moved = next_order.remove(src_idx);
    let Some(tgt_idx) = next_order.iter().position(|id| id == target_category_id) else {
        return false;
    };
    let insert_at = match placement {
        SidebarDropPlacement::Before => tgt_idx,
        SidebarDropPlacement::After => tgt_idx + 1,
        SidebarDropPlacement::IntoCategory => return false,
    };
    next_order.insert(insert_at, moved);
    if next_order == before_order {
        return false;
    }
    *category_order = next_order;
    true
}

/// Returns `true` when `source` can be dropped onto `target`.
///
/// Rejects virtual source sections (`unreads`/`muted`), incompatible or non-server-backed target
/// categories, self-drops, no-op intra-category placements, and intra-category reordering inside
/// non-`Manual` categories.
#[must_use]
pub fn can_drop_channel<S: BuildHasher>(
    source: ChannelDropSource<'_>,
    target: ChannelDropTarget<'_>,
    categories: &[ChannelCategory],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    if source.section_id == SECTION_UNREADS || source.section_id == SECTION_MUTED {
        return false;
    }
    let Some(target_cat) = categories.iter().find(|cat| {
        cat.id == target.category_id
            && is_server_backed_category(cat)
            && is_compatible_move_target(cat, source.channel_type)
    }) else {
        return false;
    };
    let current_cat =
        find_channel_category_in_slice(categories, source.channel_id, source.channel_type);
    let is_same_category = current_cat.is_some_and(|cat| cat.id == target_cat.id);

    if target.placement == SidebarDropPlacement::IntoCategory {
        return !is_same_category;
    }

    let Some(anchor_id) = target.channel_id else {
        return false;
    };
    if anchor_id == source.channel_id || !visible_channel_ids.contains(&anchor_id) {
        return false;
    }

    if effective_category_sorting(target_cat) != CategorySorting::Manual {
        return !is_same_category;
    }

    can_place_in_manual_category(
        source.channel_id,
        anchor_id,
        target.placement,
        target_cat,
        is_same_category,
    )
}

/// Applies a direct channel drop to `categories` in place, returning `true` iff category
/// membership or ordering changed.
pub fn apply_channel_drop<S: BuildHasher>(
    source: ChannelDropSource<'_>,
    target: ChannelDropTarget<'_>,
    categories: &mut [ChannelCategory],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    if !can_drop_channel(source, target, categories, visible_channel_ids) {
        return false;
    }
    for cat in categories.iter_mut() {
        cat.channel_ids.retain(|&id| id != source.channel_id);
    }
    let Some(target_cat) = categories.iter_mut().find(|c| c.id == target.category_id) else {
        return false;
    };
    let manual_anchor = (effective_category_sorting(target_cat) == CategorySorting::Manual)
        .then_some(target.channel_id)
        .flatten();
    if let (Some(anchor_id), SidebarDropPlacement::Before | SidebarDropPlacement::After) =
        (manual_anchor, target.placement)
        && let Some(pos) = target_cat
            .channel_ids
            .iter()
            .position(|&id| id == anchor_id)
    {
        let insert_at = if target.placement == SidebarDropPlacement::Before {
            pos
        } else {
            pos + 1
        };
        target_cat.channel_ids.insert(insert_at, source.channel_id);
    } else {
        target_cat.channel_ids.push(source.channel_id);
    }
    true
}

fn can_place_in_manual_category(
    source_channel_id: Uuid,
    anchor_id: Uuid,
    placement: SidebarDropPlacement,
    target_cat: &ChannelCategory,
    is_same_category: bool,
) -> bool {
    let Some(anchor_idx) = target_cat
        .channel_ids
        .iter()
        .position(|&id| id == anchor_id)
    else {
        return false;
    };
    if !is_same_category {
        return true;
    }
    let Some(src_idx) = target_cat
        .channel_ids
        .iter()
        .position(|&id| id == source_channel_id)
    else {
        return true;
    };
    match placement {
        SidebarDropPlacement::Before => src_idx + 1 != anchor_idx,
        SidebarDropPlacement::After => anchor_idx + 1 != src_idx,
        SidebarDropPlacement::IntoCategory => false,
    }
}
