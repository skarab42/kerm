//! Optimistic and server-confirmed sidebar category and read-state mutation helpers.

use std::{collections::HashMap, hash::BuildHasher};

use kerm_chat_api::models::channel::{
    BatchUpdatedCategory, CategorySorting, Channel, ChannelCategory, ChannelMember,
    UpdateChannelCategoryRequest,
};
use uuid::Uuid;

/// Field-level rollback snapshot for an optimistic single-category update.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryRollbackPatch {
    /// Previous `collapsed` value to restore on failure.
    pub collapsed: Option<bool>,
    /// Previous `muted` value to restore on failure.
    pub muted: Option<bool>,
    /// Previous `display_name` to restore on failure.
    pub display_name: Option<String>,
    /// Previous `sorting` mode to restore on failure.
    pub sorting: Option<CategorySorting>,
}

/// Outcome of an optimistic single-category mutation ready for API dispatch and rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleCategoryMutation {
    /// Server update request payload to send via `PUT .../categories/:id`.
    pub request: UpdateChannelCategoryRequest,
    /// Rollback patch restoring the mutated field if the server rejects the update.
    pub rollback: CategoryRollbackPatch,
}

/// Optimistically renames a custom category in `categories` and returns the API request plus
/// rollback patch, or `None` if no matching custom category exists.
#[must_use]
pub fn apply_optimistic_category_rename(
    categories: &mut [ChannelCategory],
    category_id: &str,
    new_name: String,
    user_id: Uuid,
    team_id: Uuid,
) -> Option<SingleCategoryMutation> {
    let cat = categories
        .iter_mut()
        .find(|c| c.kind == "custom" && c.id == category_id)?;
    let previous_name = std::mem::replace(&mut cat.display_name, new_name.clone());
    let request = cat
        .to_update_request(user_id, team_id, None, None)
        .with_display_name(new_name);
    Some(SingleCategoryMutation {
        request,
        rollback: CategoryRollbackPatch {
            display_name: Some(previous_name),
            ..CategoryRollbackPatch::default()
        },
    })
}

/// Optimistically updates a category's sort mode in `categories` and returns the API request plus
/// rollback patch, or `None` if no matching category exists.
#[must_use]
pub fn apply_optimistic_category_sort(
    categories: &mut [ChannelCategory],
    category_id: &str,
    sorting: CategorySorting,
    user_id: Uuid,
    team_id: Uuid,
) -> Option<SingleCategoryMutation> {
    let cat = categories.iter_mut().find(|c| c.id == category_id)?;
    let previous_sorting = std::mem::replace(&mut cat.sorting, sorting);
    let request = cat
        .to_update_request(user_id, team_id, None, None)
        .with_sorting(sorting);
    Some(SingleCategoryMutation {
        request,
        rollback: CategoryRollbackPatch {
            sorting: Some(previous_sorting),
            ..CategoryRollbackPatch::default()
        },
    })
}

/// Restores any fields present in `patch` on the matching category in `categories`.
///
/// Returns `true` if a matching category was found and at least one field was restored.
pub fn apply_category_rollback(
    categories: &mut [ChannelCategory],
    category_id: &str,
    patch: CategoryRollbackPatch,
) -> bool {
    let Some(existing) = categories.iter_mut().find(|c| c.id == category_id) else {
        return false;
    };
    let changed = patch.collapsed.is_some()
        || patch.muted.is_some()
        || patch.display_name.is_some()
        || patch.sorting.is_some();
    if let Some(prev_collapsed) = patch.collapsed {
        existing.collapsed = prev_collapsed;
    }
    if let Some(prev_muted) = patch.muted {
        existing.muted = prev_muted;
    }
    if let Some(prev_name) = patch.display_name {
        existing.display_name = prev_name;
    }
    if let Some(prev_sorting) = patch.sorting {
        existing.sorting = prev_sorting;
    }
    changed
}

/// Captures `(category_id, channel_ids)` pairs for every category in `categories`.
///
/// Useful for snapshotting membership before an optimistic multi-category move or reorder so it
/// can be restored via [`apply_optimistic_channel_ids`] if the server rejects the update.
#[must_use]
pub fn snapshot_channel_ids(categories: &[ChannelCategory]) -> Vec<(String, Vec<Uuid>)> {
    let mut snapshot = Vec::with_capacity(categories.len());
    for cat in categories {
        snapshot.push((cat.id.clone(), cat.channel_ids.clone()));
    }
    snapshot
}

/// Replaces `channel_ids` in place for every matching category ID in `updates`, ignoring unknown
/// category IDs.
pub fn apply_optimistic_channel_ids(
    categories: &mut [ChannelCategory],
    updates: &[(String, Vec<Uuid>)],
) {
    for (cat_id, channel_ids) in updates {
        if let Some(cat) = categories.iter_mut().find(|c| c.id == *cat_id) {
            cat.channel_ids.clone_from(channel_ids);
        }
    }
}

/// Applies planned [`UpdateChannelCategoryRequest`]s optimistically to `categories` in place.
pub fn apply_optimistic_categories_update(
    categories: &mut [ChannelCategory],
    updates: &[UpdateChannelCategoryRequest],
) {
    for req in updates {
        if let Some(cat) = categories.iter_mut().find(|c| c.id == req.id) {
            cat.display_name.clone_from(&req.display_name);
            cat.sorting = req.sorting;
            cat.muted = req.muted;
            cat.collapsed = req.collapsed;
            cat.channel_ids.clone_from(&req.channel_ids);
        }
    }
}

/// Applies a server-confirmed list of created/updated [`ChannelCategory`] records to `categories`.
///
/// Existing categories with matching IDs are replaced in place (including authoritative empty
/// `channel_ids`); new categories are appended.
pub fn apply_confirmed_categories_update(
    categories: &mut Vec<ChannelCategory>,
    updated: Vec<ChannelCategory>,
) {
    for cat in updated {
        if let Some(existing) = categories.iter_mut().find(|c| c.id == cat.id) {
            *existing = cat;
        } else {
            categories.push(cat);
        }
    }
}

/// Applies partial [`BatchUpdatedCategory`] records returned by kChat's batch
/// `PUT .../channels/categories` endpoint to `categories` in place.
///
/// For each matching category ID, replaces `channel_ids` authoritatively (including emptying it)
/// and updates `sorting` only when present (`Some`), preserving `kind`, `display_name`,
/// `collapsed`, `muted`, `user_id`, `team_id`, and existing `sorting` when kChat returns `null`.
/// Unknown category IDs are ignored.
pub fn apply_confirmed_batch_categories_update(
    categories: &mut [ChannelCategory],
    updated: Vec<BatchUpdatedCategory>,
) {
    for entry in updated {
        if let Some(existing) = categories.iter_mut().find(|c| c.id == entry.id) {
            existing.channel_ids = entry.channel_ids;
            if let Some(sorting) = entry.sorting {
                existing.sorting = sorting;
            }
        }
    }
}

/// Inserts or replaces a server-confirmed created [`ChannelCategory`] in `categories` and appends
/// its ID to `order` when not already present.
pub fn apply_confirmed_category_create(
    categories: &mut Vec<ChannelCategory>,
    order: &mut Vec<String>,
    category: ChannelCategory,
) {
    let cat_id = category.id.clone();
    apply_confirmed_categories_update(categories, vec![category]);
    if !order.iter().any(|id| id == &cat_id) {
        order.push(cat_id);
    }
}

/// Removes a deleted category from both `categories` and `order`, returning `true` if removed.
pub fn apply_confirmed_category_delete(
    categories: &mut Vec<ChannelCategory>,
    order: &mut Vec<String>,
    category_id: &str,
) -> bool {
    let prev_len = categories.len();
    categories.retain(|c| c.id != category_id);
    order.retain(|id| id != category_id);
    categories.len() != prev_len
}

/// Replaces `order` with the server-confirmed category display order.
pub fn apply_confirmed_category_order(order: &mut Vec<String>, new_order: Vec<String>) {
    *order = new_order;
}

/// Resets local unread and mention counters for each channel in `channel_ids` to match its
/// current `total_msg_count` / `total_msg_count_root`, returning `true` if any member changed.
pub fn apply_channels_marked_read<S: BuildHasher>(
    channels: &[Channel],
    members: &mut HashMap<Uuid, ChannelMember, S>,
    channel_ids: &[Uuid],
) -> bool {
    let mut changed = false;
    for &ch_id in channel_ids {
        if let Some(ch) = channels.iter().find(|c| c.id == ch_id)
            && let Some(member) = members.get_mut(&ch_id)
        {
            let already_read = member.msg_count == ch.total_msg_count
                && member.msg_count_root == ch.total_msg_count_root
                && member.mention_count == 0
                && member.mention_count_root == 0
                && member.urgent_mention_count == 0;
            if !already_read {
                member.msg_count = ch.total_msg_count;
                member.msg_count_root = ch.total_msg_count_root;
                member.mention_count = 0;
                member.mention_count_root = 0;
                member.urgent_mention_count = 0;
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kerm_chat_api::models::channel::{
        BatchUpdatedCategory, CategorySorting, Channel, ChannelCategory, ChannelMember,
    };
    use uuid::Uuid;

    use super::*;

    fn sample_cat(id: &str, kind: &str, name: &str) -> ChannelCategory {
        ChannelCategory {
            id: id.to_owned(),
            user_id: None,
            team_id: None,
            kind: kind.to_owned(),
            display_name: name.to_owned(),
            channel_ids: Vec::new(),
            muted: false,
            collapsed: false,
            sorting: CategorySorting::Default,
        }
    }

    fn sample_channel(id: u128, total_msgs: u64) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": "General",
            "name": "general",
            "total_msg_count": total_msgs,
            "total_msg_count_root": total_msgs,
        }))
    }

    #[test]
    fn optimistic_category_rename_and_rollback_work_only_for_custom_categories() {
        let uid = Uuid::from_u128(1);
        let tid = Uuid::from_u128(2);
        let mut cats = vec![
            sample_cat("ch", "channels", "Channels"),
            sample_cat("c1", "custom", "Ops"),
        ];

        assert_eq!(
            apply_optimistic_category_rename(&mut cats, "ch", "Renamed".to_owned(), uid, tid),
            None
        );
        assert_eq!(
            apply_optimistic_category_rename(&mut cats, "missing", "Renamed".to_owned(), uid, tid),
            None
        );

        let mutation =
            apply_optimistic_category_rename(&mut cats, "c1", "Platform".to_owned(), uid, tid);
        assert!(mutation.is_some());
        if let Some(m) = mutation {
            assert_eq!(cats[1].display_name, "Platform");
            assert_eq!(m.request.display_name, "Platform");
            assert_eq!(m.rollback.display_name.as_deref(), Some("Ops"));
            assert!(apply_category_rollback(&mut cats, "c1", m.rollback));
            assert_eq!(cats[1].display_name, "Ops");
        }
    }

    #[test]
    fn optimistic_category_sort_and_rollback_restore_previous_mode() {
        let uid = Uuid::from_u128(1);
        let tid = Uuid::from_u128(2);
        let mut cats = vec![sample_cat("ch", "channels", "Channels")];

        assert_eq!(
            apply_optimistic_category_sort(&mut cats, "missing", CategorySorting::Recent, uid, tid),
            None
        );

        let mutation =
            apply_optimistic_category_sort(&mut cats, "ch", CategorySorting::Recent, uid, tid);
        assert!(mutation.is_some());
        if let Some(m) = mutation {
            assert_eq!(cats[0].sorting, CategorySorting::Recent);
            assert_eq!(m.request.sorting, CategorySorting::Recent);
            assert_eq!(m.rollback.sorting, Some(CategorySorting::Default));
            assert!(apply_category_rollback(&mut cats, "ch", m.rollback));
            assert_eq!(cats[0].sorting, CategorySorting::Default);
        }
    }

    #[test]
    fn apply_category_rollback_handles_collapsed_muted_empty_patch_and_missing_id() {
        let mut cats = vec![sample_cat("c1", "custom", "Ops")];
        cats[0].collapsed = true;
        cats[0].muted = true;

        assert!(!apply_category_rollback(
            &mut cats,
            "missing",
            CategoryRollbackPatch {
                collapsed: Some(false),
                ..CategoryRollbackPatch::default()
            }
        ));
        assert!(!apply_category_rollback(
            &mut cats,
            "c1",
            CategoryRollbackPatch::default()
        ));
        assert!(apply_category_rollback(
            &mut cats,
            "c1",
            CategoryRollbackPatch {
                collapsed: Some(false),
                ..CategoryRollbackPatch::default()
            }
        ));
        assert!(!cats[0].collapsed);
        assert!(cats[0].muted);

        assert!(apply_category_rollback(
            &mut cats,
            "c1",
            CategoryRollbackPatch {
                muted: Some(false),
                ..CategoryRollbackPatch::default()
            }
        ));
        assert!(!cats[0].muted);
    }

    #[test]
    fn snapshot_and_apply_optimistic_channel_ids_roundtrip_and_ignore_unknown_ids() {
        let (ch_a, ch_b, ch_c) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
        );
        let mut ops = sample_cat("cat-ops", "custom", "Ops");
        ops.channel_ids = vec![ch_a, ch_b];
        ops.muted = true;
        let mut ch = sample_cat("cat-ch", "channels", "Channels");
        ch.channel_ids = vec![ch_c];
        let mut cats = vec![ops, ch];

        let snapshot = snapshot_channel_ids(&cats);
        assert_eq!(
            snapshot,
            vec![
                ("cat-ops".to_owned(), vec![ch_a, ch_b]),
                ("cat-ch".to_owned(), vec![ch_c]),
            ]
        );

        apply_optimistic_channel_ids(
            &mut cats,
            &[
                ("cat-ops".to_owned(), vec![ch_b]),
                ("cat-ch".to_owned(), vec![ch_a, ch_c]),
                ("unknown-cat".to_owned(), vec![ch_a]),
            ],
        );
        assert_eq!(cats[0].channel_ids, vec![ch_b]);
        assert!(cats[0].muted);
        assert_eq!(cats[1].channel_ids, vec![ch_a, ch_c]);

        apply_optimistic_channel_ids(&mut cats, &snapshot);
        assert_eq!(cats[0].channel_ids, vec![ch_a, ch_b]);
        assert_eq!(cats[1].channel_ids, vec![ch_c]);
    }

    #[test]
    fn apply_confirmed_category_create_appends_once_and_updates_existing() {
        let mut cats = vec![sample_cat("c1", "custom", "Ops")];
        let mut order = vec!["c1".to_owned()];

        apply_confirmed_category_create(&mut cats, &mut order, sample_cat("c2", "custom", "SRE"));
        assert_eq!(cats.len(), 2);
        assert_eq!(order, vec!["c1".to_owned(), "c2".to_owned()]);

        // Re-applying with same ID replaces in place without duplicating order entry.
        apply_confirmed_category_create(
            &mut cats,
            &mut order,
            sample_cat("c2", "custom", "SRE & Infra"),
        );
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[1].display_name, "SRE & Infra");
        assert_eq!(order, vec!["c1".to_owned(), "c2".to_owned()]);
    }

    #[test]
    fn apply_channels_marked_read_resets_counters_and_reports_changes()
    -> Result<(), serde_json::Error> {
        let ch1 = sample_channel(1, 10)?;
        let ch2 = sample_channel(2, 5)?;
        let m1: ChannelMember = serde_json::from_value(serde_json::json!({
            "channel_id": ch1.id,
            "user_id": Uuid::from_u128(99),
            "msg_count": 6,
            "msg_count_root": 7,
            "mention_count": 2,
            "mention_count_root": 1,
            "urgent_mention_count": 1,
        }))?;
        let m2: ChannelMember = serde_json::from_value(serde_json::json!({
            "channel_id": ch2.id,
            "user_id": Uuid::from_u128(99),
            "msg_count": 5,
            "msg_count_root": 5,
            "mention_count": 0,
            "mention_count_root": 0,
            "urgent_mention_count": 0,
        }))?;
        let channels = vec![ch1.clone(), ch2.clone()];
        let mut members = HashMap::from([(ch1.id, m1), (ch2.id, m2)]);

        // Already-read channel reports no change.
        assert!(!apply_channels_marked_read(
            &channels,
            &mut members,
            &[ch2.id]
        ));
        // Unknown channel reports no change.
        assert!(!apply_channels_marked_read(
            &channels,
            &mut members,
            &[Uuid::from_u128(999)]
        ));
        // Unread channel resets all counts and reports change.
        assert!(apply_channels_marked_read(
            &channels,
            &mut members,
            &[ch1.id]
        ));
        let updated = &members[&ch1.id];
        assert_eq!(updated.msg_count, 10);
        assert_eq!(updated.msg_count_root, 10);
        assert_eq!(updated.mention_count, 0);
        assert_eq!(updated.mention_count_root, 0);
        assert_eq!(updated.urgent_mention_count, 0);
        // Second call is now a no-op.
        assert!(!apply_channels_marked_read(
            &channels,
            &mut members,
            &[ch1.id]
        ));
        Ok(())
    }

    #[test]
    fn apply_confirmed_batch_categories_update_merges_fields_and_preserves_metadata() {
        let (uid, tid) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let (ch_a, ch_b) = (Uuid::from_u128(10), Uuid::from_u128(11));
        let mut ops = sample_cat("cat-ops", "custom", "Ops");
        ops.user_id = Some(uid);
        ops.team_id = Some(tid);
        ops.channel_ids = vec![ch_a];
        ops.muted = true;
        ops.collapsed = true;
        ops.sorting = CategorySorting::Alphabetical;
        let mut ch = sample_cat("cat-ch", "channels", "Channels");
        ch.channel_ids = vec![ch_b];
        let mut cats = vec![ops, ch];

        apply_confirmed_batch_categories_update(
            &mut cats,
            vec![
                BatchUpdatedCategory {
                    id: "cat-ops".to_owned(),
                    channel_ids: Vec::new(),
                    sorting: None,
                },
                BatchUpdatedCategory {
                    id: "cat-ch".to_owned(),
                    channel_ids: vec![ch_a, ch_b],
                    sorting: Some(CategorySorting::Recent),
                },
                BatchUpdatedCategory {
                    id: "unknown-cat".to_owned(),
                    channel_ids: vec![ch_a],
                    sorting: Some(CategorySorting::Manual),
                },
            ],
        );

        assert_eq!(cats.len(), 2);
        assert_eq!(cats[0].channel_ids, Vec::<Uuid>::new());
        assert_eq!(cats[0].sorting, CategorySorting::Alphabetical);
        assert_eq!(
            (cats[0].kind.as_str(), cats[0].display_name.as_str()),
            ("custom", "Ops")
        );
        assert!(cats[0].collapsed && cats[0].muted);
        assert_eq!((cats[0].user_id, cats[0].team_id), (Some(uid), Some(tid)));
        assert_eq!(cats[1].channel_ids, vec![ch_a, ch_b]);
        assert_eq!(cats[1].sorting, CategorySorting::Recent);
    }
}
