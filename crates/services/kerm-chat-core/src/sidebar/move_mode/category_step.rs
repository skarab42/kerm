//! Pure category stepping and ordering helpers for interactive sidebar Move/Reorder mode.

use std::collections::HashSet;

use kerm_chat_api::models::channel::ChannelCategory;

use super::channel_step::is_server_backed_category;
use crate::sidebar::{ordered_categories, plan_reorder_category};

/// Normalizes `order` against `categories`, dropping stale IDs and appending unlisted categories.
pub(super) fn normalized_category_order(cats: &[ChannelCategory], order: &[String]) -> Vec<String> {
    let ordered = ordered_categories(cats, order);
    ordered.into_iter().map(|c| c.id.clone()).collect()
}

/// Returns server-backed categories ordered by `category_order`.
pub(super) fn ordered_server_backed_categories<'a>(
    categories: &'a [ChannelCategory],
    category_order: &[String],
) -> Vec<&'a ChannelCategory> {
    ordered_categories(categories, category_order)
        .into_iter()
        .filter(|cat| is_server_backed_category(cat))
        .collect()
}

/// Steps `category_id` by `delta` (`< 0` up, `> 0` down) within `category_order`, skipping hidden
/// categories when `visible_categories` is `Some`.
pub(super) fn step_category_order(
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
