//! Pure channel stepping logic for interactive sidebar Move/Reorder mode.

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory, ChannelType};
use uuid::Uuid;

use super::category_step::ordered_server_backed_categories;
use crate::sidebar::{
    SECTION_CHANNELS, SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, default_category_kind,
    effective_section_sorting, is_compatible_move_target,
};

/// Borrowed target coordinates for stepping a grabbed channel.
pub(super) struct ChannelStepTarget {
    pub(super) channel_id: Uuid,
    pub(super) channel_type: ChannelType,
}

/// Returns `true` when `cat` is a supported server-backed sidebar category.
pub(super) fn is_server_backed_category(cat: &ChannelCategory) -> bool {
    matches!(
        cat.kind.as_str(),
        "favorites" | "custom" | "channels" | "direct_messages"
    )
}

/// Resolves the effective sorting mode for a server-backed [`ChannelCategory`] without allocating.
pub(super) fn effective_category_sorting(cat: &ChannelCategory) -> CategorySorting {
    let section_id = match cat.kind.as_str() {
        "channels" => SECTION_CHANNELS,
        "direct_messages" => SECTION_DIRECT_MESSAGES,
        "favorites" => SECTION_FAVORITES,
        _ => "",
    };
    effective_section_sorting(section_id, cat.sorting)
}

/// Finds the server-backed category currently owning `channel_id` directly in `categories` without
/// allocating, falling back to the channel's default standard category when uncategorized.
pub(super) fn find_channel_category_in_slice(
    categories: &[ChannelCategory],
    channel_id: Uuid,
    channel_type: ChannelType,
) -> Option<&ChannelCategory> {
    categories
        .iter()
        .find(|cat| is_server_backed_category(cat) && cat.channel_ids.contains(&channel_id))
        .or_else(|| {
            let fallback_kind = default_category_kind(channel_type);
            categories
                .iter()
                .find(|cat| is_server_backed_category(cat) && cat.kind == fallback_kind)
        })
}

/// Finds the server-backed category currently owning `channel_id`, falling back to the channel's
/// default standard category (`channels` or `direct_messages`) when uncategorized.
pub(super) fn find_channel_category<'a>(
    ordered: &[&'a ChannelCategory],
    channel_id: Uuid,
    channel_type: ChannelType,
) -> Option<&'a ChannelCategory> {
    ordered
        .iter()
        .copied()
        .find(|cat| cat.channel_ids.contains(&channel_id))
        .or_else(|| {
            let fallback_kind = default_category_kind(channel_type);
            ordered
                .iter()
                .copied()
                .find(|cat| cat.kind == fallback_kind)
        })
}

/// Steps `target` by `delta` (`< 0` up, `> 0` down), returning `true` if its position changed.
pub(super) fn step_channel_position<S: BuildHasher>(
    target: &ChannelStepTarget,
    delta: isize,
    categories: &mut [ChannelCategory],
    category_order: &[String],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    if delta == 0 {
        return false;
    }
    let moving_up = delta < 0;
    let mut moved = false;
    for _ in 0..delta.unsigned_abs() {
        if !step_channel_once(
            target,
            moving_up,
            categories,
            category_order,
            visible_channel_ids,
        ) {
            break;
        }
        moved = true;
    }
    moved
}

fn step_channel_once<S: BuildHasher>(
    target: &ChannelStepTarget,
    moving_up: bool,
    categories: &mut [ChannelCategory],
    category_order: &[String],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    let ordered = ordered_server_backed_categories(categories, category_order);
    let current_cat_id = find_channel_category(&ordered, target.channel_id, target.channel_type)
        .map(|cat| cat.id.clone());
    let Some(current_cat_id) = current_cat_id else {
        return jump_uncategorized_without_fallback(target, moving_up, categories, category_order);
    };

    if try_reorder_within_manual_category(
        target.channel_id,
        &current_cat_id,
        moving_up,
        categories,
        visible_channel_ids,
    ) {
        return true;
    }

    jump_to_adjacent_compatible_category(
        target,
        &current_cat_id,
        moving_up,
        categories,
        category_order,
    )
}

fn try_reorder_within_manual_category<S: BuildHasher>(
    channel_id: Uuid,
    current_cat_id: &str,
    moving_up: bool,
    categories: &mut [ChannelCategory],
    visible_channel_ids: &HashSet<Uuid, S>,
) -> bool {
    let Some(cat) = categories.iter_mut().find(|c| c.id == current_cat_id) else {
        return false;
    };
    if effective_category_sorting(cat) != CategorySorting::Manual {
        return false;
    }
    let Some(sibling_id) =
        find_adjacent_visible_sibling(&cat.channel_ids, channel_id, moving_up, visible_channel_ids)
    else {
        return false;
    };

    cat.channel_ids.retain(|&id| id != channel_id);
    if let Some(pos) = cat.channel_ids.iter().position(|&id| id == sibling_id) {
        let insert_at = if moving_up { pos } else { pos + 1 };
        cat.channel_ids.insert(insert_at, channel_id);
        return true;
    }
    false
}

fn find_adjacent_visible_sibling<S: BuildHasher>(
    channel_ids: &[Uuid],
    channel_id: Uuid,
    moving_up: bool,
    visible_channel_ids: &HashSet<Uuid, S>,
) -> Option<Uuid> {
    let is_visible_sibling = |&id: &Uuid| id != channel_id && visible_channel_ids.contains(&id);
    match channel_ids.iter().position(|&id| id == channel_id) {
        Some(cur_idx) if moving_up => channel_ids[..cur_idx]
            .iter()
            .rev()
            .copied()
            .find(is_visible_sibling),
        Some(cur_idx) => channel_ids[(cur_idx + 1)..]
            .iter()
            .copied()
            .find(is_visible_sibling),
        // Uncategorized channel in a Manual fallback category is rendered at the bottom.
        None if moving_up => channel_ids.iter().rev().copied().find(is_visible_sibling),
        None => None,
    }
}

fn jump_to_adjacent_compatible_category(
    target: &ChannelStepTarget,
    current_cat_id: &str,
    moving_up: bool,
    categories: &mut [ChannelCategory],
    category_order: &[String],
) -> bool {
    let ordered = ordered_server_backed_categories(categories, category_order);
    let Some(cur_pos) = ordered.iter().position(|cat| cat.id == current_cat_id) else {
        return false;
    };
    let next_cat_id = if moving_up {
        ordered[..cur_pos]
            .iter()
            .rev()
            .find(|cat| is_compatible_move_target(cat, target.channel_type))
    } else {
        ordered[(cur_pos + 1)..]
            .iter()
            .find(|cat| is_compatible_move_target(cat, target.channel_type))
    }
    .map(|cat| cat.id.clone());
    let Some(next_cat_id) = next_cat_id else {
        return false;
    };
    move_channel_into_category(target.channel_id, &next_cat_id, moving_up, categories)
}

fn jump_uncategorized_without_fallback(
    target: &ChannelStepTarget,
    moving_up: bool,
    categories: &mut [ChannelCategory],
    category_order: &[String],
) -> bool {
    if !moving_up {
        return false;
    }
    let next_cat_id = ordered_server_backed_categories(categories, category_order)
        .into_iter()
        .rev()
        .find(|cat| is_compatible_move_target(cat, target.channel_type))
        .map(|cat| cat.id.clone());
    let Some(next_cat_id) = next_cat_id else {
        return false;
    };
    move_channel_into_category(target.channel_id, &next_cat_id, true, categories)
}

fn move_channel_into_category(
    channel_id: Uuid,
    target_cat_id: &str,
    append_at_end: bool,
    categories: &mut [ChannelCategory],
) -> bool {
    for cat in categories.iter_mut() {
        cat.channel_ids.retain(|&id| id != channel_id);
    }
    let Some(target_cat) = categories.iter_mut().find(|c| c.id == target_cat_id) else {
        return false;
    };
    if append_at_end {
        target_cat.channel_ids.push(channel_id);
    } else {
        target_cat.channel_ids.insert(0, channel_id);
    }
    true
}
