//! Pure, UI-agnostic sidebar category mutation planners, preference helpers, and state updaters.

use kerm_app::{
    fuzzy::{FuzzyMatcher, FuzzyQuery},
    sanitize_display_text,
};
use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelType, UpdateChannelCategoryRequest},
    user::UserPreference,
};
use uuid::Uuid;

use super::{
    SECTION_MUTED, SidebarBuildContext, is_channel_entry_unread, ordered_categories,
    partition_sidebar_channels,
};

/// Mattermost/kChat user preference category for sidebar settings.
pub const SIDEBAR_SETTINGS_CATEGORY: &str = "sidebar_settings";

/// Mattermost/kChat user preference key controlling the optional top `UNREADS` section.
pub const SHOW_UNREAD_SECTION_PREF: &str = "show_unread_section";

/// Candidate destination category when moving a channel between sidebar categories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveTarget {
    /// Server category ID (`ChannelCategory::id`).
    pub category_id: String,
    /// Category kind (`"favorites"`, `"custom"`, `"channels"`, `"direct_messages"`).
    pub kind: String,
    /// Category display name as returned by the server.
    pub display_name: String,
    /// `true` when the channel currently belongs to this category.
    pub is_current: bool,
}

/// Parses the `sidebar_settings / show_unread_section` user preference (`false` when absent).
#[must_use]
pub fn parse_show_unread_section_pref(prefs: &[UserPreference]) -> bool {
    prefs
        .iter()
        .find(|p| p.category == SIDEBAR_SETTINGS_CATEGORY && p.name == SHOW_UNREAD_SECTION_PREF)
        .is_some_and(|p| p.value.trim().eq_ignore_ascii_case("true"))
}

/// Builds the [`UserPreference`] payload toggling `sidebar_settings / show_unread_section`.
#[must_use]
pub fn build_show_unread_section_pref(user_id: Uuid, enabled: bool) -> UserPreference {
    UserPreference {
        user_id,
        category: SIDEBAR_SETTINGS_CATEGORY.to_owned(),
        name: SHOW_UNREAD_SECTION_PREF.to_owned(),
        value: if enabled { "true" } else { "false" }.to_owned(),
    }
}

/// Returns `true` when the workspace has reached its cloud plan custom sidebar category limit.
#[must_use]
pub fn category_quota_reached(categories: &[ChannelCategory], limit: Option<u32>) -> bool {
    let Some(limit) = limit else {
        return false;
    };
    let custom_count = categories.iter().filter(|c| c.kind == "custom").count();
    custom_count >= usize::try_from(limit).unwrap_or(usize::MAX)
}

/// Sanitizes and trims a user-supplied custom sidebar category name, rejecting blank or
/// control-only input.
#[must_use]
pub fn validate_category_name(raw: &str) -> Option<String> {
    let cleaned = sanitize_display_text(raw);
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Plans the category updates needed to toggle `channel`'s favorite status.
///
/// Moves `channel` into `"favorites"` if not currently favorited; otherwise moves it back to
/// `"direct_messages"` (for Direct/Group channels) or `"channels"` (for Public/Private channels).
#[must_use]
pub fn plan_favorite_toggle(
    channel: &Channel,
    categories: &[ChannelCategory],
    user_id: Uuid,
    team_id: Uuid,
) -> Option<Vec<UpdateChannelCategoryRequest>> {
    let in_favorites = categories
        .iter()
        .any(|c| c.kind == "favorites" && c.channel_ids.contains(&channel.id));
    let target_kind = if in_favorites {
        if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
            "direct_messages"
        } else {
            "channels"
        }
    } else {
        "favorites"
    };
    let target = categories.iter().find(|c| c.kind == target_kind)?;
    plan_move_channel(channel.id, &target.id, categories, user_id, team_id)
}

/// Lists eligible destination categories for moving `channel`, ordered by `order`.
///
/// Public/private channels can move to `favorites`, any `custom` category, or `channels`;
/// direct/group channels can move to `favorites`, any `custom` category, or `direct_messages`.
#[must_use]
pub fn eligible_move_targets(
    channel: &Channel,
    categories: &[ChannelCategory],
    order: &[String],
) -> Vec<MoveTarget> {
    let default_kind = if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
        "direct_messages"
    } else {
        "channels"
    };
    ordered_categories(categories, order)
        .into_iter()
        .filter(|cat| cat.kind == "favorites" || cat.kind == "custom" || cat.kind == default_kind)
        .map(|cat| MoveTarget {
            category_id: cat.id.clone(),
            kind: cat.kind.clone(),
            display_name: cat.display_name.clone(),
            is_current: cat.channel_ids.contains(&channel.id),
        })
        .collect()
}

/// Plans the minimal set of [`UpdateChannelCategoryRequest`]s to move `channel_id` into
/// `target_category_id` (removing it from any current category and inserting it at the front
/// of the target category).
///
/// Returns `None` if `target_category_id` does not exist or already contains `channel_id`.
#[must_use]
pub fn plan_move_channel(
    channel_id: Uuid,
    target_category_id: &str,
    categories: &[ChannelCategory],
    user_id: Uuid,
    team_id: Uuid,
) -> Option<Vec<UpdateChannelCategoryRequest>> {
    let target = categories.iter().find(|c| c.id == target_category_id)?;
    if target.channel_ids.contains(&channel_id) {
        return None;
    }

    let mut updates = Vec::new();
    for cat in categories {
        if cat.id == target_category_id {
            let mut next_ids = Vec::with_capacity(cat.channel_ids.len() + 1);
            next_ids.push(channel_id);
            next_ids.extend(cat.channel_ids.iter().copied());
            updates.push(
                cat.to_update_request(user_id, team_id, None, None)
                    .with_channel_ids(next_ids),
            );
        } else if cat.channel_ids.contains(&channel_id) {
            let next_ids: Vec<Uuid> = cat
                .channel_ids
                .iter()
                .copied()
                .filter(|&id| id != channel_id)
                .collect();
            updates.push(
                cat.to_update_request(user_id, team_id, None, None)
                    .with_channel_ids(next_ids),
            );
        }
    }
    (!updates.is_empty()).then_some(updates)
}

/// Computes the next category ID order after shifting `category_id` by `delta` positions
/// (`-1` up, `+1` down) within the normalized order of `categories`.
///
/// Returns `None` if `delta == 0`, `category_id` is not found, or the move is out of bounds.
#[must_use]
pub fn plan_reorder_category(
    category_id: &str,
    delta: isize,
    categories: &[ChannelCategory],
    current_order: &[String],
) -> Option<Vec<String>> {
    if delta == 0 {
        return None;
    }
    let mut order: Vec<String> = ordered_categories(categories, current_order)
        .into_iter()
        .map(|cat| cat.id.clone())
        .collect();
    let idx = order.iter().position(|id| id == category_id)?;
    let next_idx = idx.checked_add_signed(delta)?;
    if next_idx >= order.len() {
        return None;
    }
    let moved = order.remove(idx);
    order.insert(next_idx, moved);
    Some(order)
}

/// Returns all channel IDs inside `section_id` matching [`is_channel_entry_unread`].
#[must_use]
pub fn unread_channel_ids_in_section(section_id: &str, ctx: &SidebarBuildContext<'_>) -> Vec<Uuid> {
    let (sections, muted) = partition_sidebar_channels(ctx);
    if section_id == SECTION_MUTED {
        return muted
            .into_iter()
            .filter(is_channel_entry_unread)
            .map(|e| e.channel.id)
            .collect();
    }
    sections
        .into_iter()
        .find(|s| s.id == section_id)
        .map_or_default(|s| {
            s.items
                .into_iter()
                .filter(is_channel_entry_unread)
                .map(|e| e.channel.id)
                .collect()
        })
}

/// Resolves a user-supplied category query against eligible [`MoveTarget`]s.
///
/// Matches standard category aliases (`"favorites"` / `"fav"`, `"channels"`, `"direct_messages"`
/// / `"dms"`) and custom category display names case-insensitively, falling back to smart-case
/// fuzzy matching on `display_name`.
#[must_use]
pub fn resolve_move_target<'a>(
    targets: &'a [MoveTarget],
    raw_query: &str,
) -> Option<&'a MoveTarget> {
    let needle = raw_query.trim();
    if needle.is_empty() {
        return None;
    }
    let lower = needle.to_lowercase();
    let alias_kind = match lower.as_str() {
        "favorites" | "favorite" | "fav" => Some("favorites"),
        "channels" | "channel" => Some("channels"),
        "direct_messages" | "direct messages" | "dms" | "dm" => Some("direct_messages"),
        _ => None,
    };
    if let Some(kind) = alias_kind
        && let Some(target) = targets.iter().find(|t| t.kind == kind)
    {
        return Some(target);
    }
    if let Some(exact) = targets
        .iter()
        .find(|t| t.display_name.to_lowercase() == lower || t.kind.eq_ignore_ascii_case(needle))
    {
        return Some(exact);
    }
    let query = FuzzyQuery::new(needle);
    let mut matcher = FuzzyMatcher::new();
    targets
        .iter()
        .enumerate()
        .filter_map(|(idx, target)| {
            let score = matcher.score_any(&[&target.display_name, &target.kind], &query)?;
            Some(((score, std::cmp::Reverse(idx)), target))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, target)| target)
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

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kerm_chat_api::models::{
        channel::{CategorySorting, Channel, ChannelCategory, ChannelMember},
        user::UserPreference,
    };
    use uuid::Uuid;

    use super::*;
    use crate::sidebar::{SECTION_CHANNELS, SECTION_UNREADS};

    fn sample_channel(id: u128, kind: &str, name: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": kind,
            "display_name": name,
            "name": name.to_lowercase(),
            "total_msg_count": 5,
            "total_msg_count_root": 5,
        }))
    }

    fn sample_cat(id: &str, kind: &str, name: &str, ids: Vec<Uuid>) -> ChannelCategory {
        ChannelCategory {
            id: id.to_owned(),
            user_id: None,
            team_id: None,
            kind: kind.to_owned(),
            display_name: name.to_owned(),
            channel_ids: ids,
            muted: false,
            collapsed: false,
            sorting: CategorySorting::Default,
        }
    }

    #[test]
    fn show_unread_section_pref_roundtrips() {
        let uid = Uuid::from_u128(1);
        assert!(!parse_show_unread_section_pref(&[]));
        let enabled = build_show_unread_section_pref(uid, true);
        assert!(parse_show_unread_section_pref(&[enabled]));
        let disabled = build_show_unread_section_pref(uid, false);
        assert!(!parse_show_unread_section_pref(&[disabled]));
        let case_insensitive = UserPreference {
            user_id: uid,
            category: SIDEBAR_SETTINGS_CATEGORY.to_owned(),
            name: SHOW_UNREAD_SECTION_PREF.to_owned(),
            value: " TRUE ".to_owned(),
        };
        assert!(parse_show_unread_section_pref(&[case_insensitive]));
    }

    #[test]
    fn validate_category_name_trims_sanitizes_and_rejects_blank_input() {
        assert_eq!(validate_category_name(""), None);
        assert_eq!(validate_category_name("   \t\n  "), None);
        assert_eq!(validate_category_name("\x1b[31m\x1b[0m\u{0007}"), None);
        assert_eq!(
            validate_category_name("  Project Alpha  "),
            Some("Project Alpha".to_owned())
        );
        assert_eq!(
            validate_category_name("  \x1b[31mOps & Infra\x1b[0m "),
            Some("Ops & Infra".to_owned())
        );
    }

    #[test]
    fn category_quota_reached_counts_only_custom_categories() {
        let cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![]),
            sample_cat("c1", "custom", "Ops", vec![]),
            sample_cat("ch", "channels", "Channels", vec![]),
        ];
        assert!(!category_quota_reached(&cats, None));
        assert!(!category_quota_reached(&cats, Some(2)));
        assert!(category_quota_reached(&cats, Some(1)));
        assert!(category_quota_reached(&cats, Some(0)));
    }

    #[test]
    fn plan_favorite_toggle_moves_to_favorites_and_back_to_default_bucket()
    -> Result<(), serde_json::Error> {
        let uid = Uuid::from_u128(1);
        let tid = Uuid::from_u128(2);
        let pub_ch = sample_channel(10, "O", "General")?;
        let dm_ch = sample_channel(11, "D", "Alice")?;
        let cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![dm_ch.id]),
            sample_cat("ch", "channels", "Channels", vec![pub_ch.id]),
            sample_cat("dm", "direct_messages", "Direct Messages", vec![]),
        ];

        // Favorite a public channel -> removed from channels, prepended to favorites.
        let fav_updates = plan_favorite_toggle(&pub_ch, &cats, uid, tid);
        assert_eq!(fav_updates.as_ref().map(Vec::len), Some(2));
        if let Some(updates) = fav_updates {
            assert_eq!(updates[0].id, "fav");
            assert_eq!(updates[0].channel_ids, vec![pub_ch.id, dm_ch.id]);
            assert_eq!(updates[1].id, "ch");
            assert_eq!(updates[1].channel_ids, Vec::<Uuid>::new());
        }

        // Unfavorite a DM -> removed from favorites, moved back to direct_messages.
        let unfav_updates = plan_favorite_toggle(&dm_ch, &cats, uid, tid);
        assert_eq!(unfav_updates.as_ref().map(Vec::len), Some(2));
        if let Some(updates) = unfav_updates {
            assert_eq!(updates[0].id, "fav");
            assert_eq!(updates[0].channel_ids, Vec::<Uuid>::new());
            assert_eq!(updates[1].id, "dm");
            assert_eq!(updates[1].channel_ids, vec![dm_ch.id]);
        }
        Ok(())
    }

    #[test]
    fn eligible_move_targets_filters_by_channel_kind_and_marks_current()
    -> Result<(), serde_json::Error> {
        let pub_ch = sample_channel(10, "O", "General")?;
        let dm_ch = sample_channel(11, "D", "Alice")?;
        let cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![]),
            sample_cat("c1", "custom", "Ops", vec![pub_ch.id]),
            sample_cat("ch", "channels", "Channels", vec![]),
            sample_cat("dm", "direct_messages", "Direct Messages", vec![dm_ch.id]),
        ];
        let order = vec![
            "fav".to_owned(),
            "c1".to_owned(),
            "ch".to_owned(),
            "dm".to_owned(),
        ];

        let pub_targets = eligible_move_targets(&pub_ch, &cats, &order);
        let pub_ids: Vec<(&str, bool)> = pub_targets
            .iter()
            .map(|t| (t.category_id.as_str(), t.is_current))
            .collect();
        assert_eq!(pub_ids, vec![("fav", false), ("c1", true), ("ch", false)]);

        let dm_targets = eligible_move_targets(&dm_ch, &cats, &order);
        let dm_ids: Vec<(&str, bool)> = dm_targets
            .iter()
            .map(|t| (t.category_id.as_str(), t.is_current))
            .collect();
        assert_eq!(dm_ids, vec![("fav", false), ("c1", false), ("dm", true)]);
        Ok(())
    }

    #[test]
    fn plan_move_channel_returns_none_for_noop_or_unknown_target() {
        let uid = Uuid::from_u128(1);
        let tid = Uuid::from_u128(2);
        let ch = Uuid::from_u128(10);
        let cats = vec![
            sample_cat("c1", "custom", "Ops", vec![ch]),
            sample_cat("ch", "channels", "Channels", vec![]),
        ];
        assert_eq!(plan_move_channel(ch, "c1", &cats, uid, tid), None);
        assert_eq!(plan_move_channel(ch, "missing", &cats, uid, tid), None);
    }

    #[test]
    fn plan_reorder_category_swaps_neighbors_and_checks_bounds() {
        let cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![]),
            sample_cat("c1", "custom", "Ops", vec![]),
            sample_cat("ch", "channels", "Channels", vec![]),
        ];
        let order = vec!["fav".to_owned(), "c1".to_owned(), "ch".to_owned()];

        assert_eq!(plan_reorder_category("fav", -1, &cats, &order), None);
        assert_eq!(plan_reorder_category("ch", 1, &cats, &order), None);
        assert_eq!(plan_reorder_category("c1", 0, &cats, &order), None);
        assert_eq!(plan_reorder_category("missing", 1, &cats, &order), None);
        assert_eq!(
            plan_reorder_category("c1", -1, &cats, &order),
            Some(vec!["c1".to_owned(), "fav".to_owned(), "ch".to_owned()])
        );
        assert_eq!(
            plan_reorder_category("c1", 1, &cats, &order),
            Some(vec!["fav".to_owned(), "ch".to_owned(), "c1".to_owned()])
        );
        assert_eq!(
            plan_reorder_category("fav", 2, &cats, &order),
            Some(vec!["c1".to_owned(), "ch".to_owned(), "fav".to_owned()])
        );
        assert_eq!(
            plan_reorder_category("ch", -2, &cats, &order),
            Some(vec!["ch".to_owned(), "fav".to_owned(), "c1".to_owned()])
        );
    }

    fn sample_member(
        channel_id: Uuid,
        msg_count_root: u64,
        mention_count_root: u64,
        muted: bool,
    ) -> Result<ChannelMember, serde_json::Error> {
        let notify = if muted {
            serde_json::json!({ "mark_unread": "mention" })
        } else {
            serde_json::json!({})
        };
        serde_json::from_value(serde_json::json!({
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(99),
            "msg_count_root": msg_count_root,
            "mention_count_root": mention_count_root,
            "notify_props": notify,
        }))
    }

    #[test]
    fn unread_channel_ids_in_section_handles_regular_unreads_and_muted_sections()
    -> Result<(), serde_json::Error> {
        let ch_unread = sample_channel(1, "O", "Alpha")?;
        let ch_read = sample_channel(2, "O", "Beta")?;
        let ch_muted_mention = sample_channel(3, "O", "Alerts")?;
        let channels = vec![ch_unread.clone(), ch_read.clone(), ch_muted_mention.clone()];
        let members = HashMap::from([
            (ch_unread.id, sample_member(ch_unread.id, 2, 0, false)?),
            (ch_read.id, sample_member(ch_read.id, 5, 0, false)?),
            (
                ch_muted_mention.id,
                sample_member(ch_muted_mention.id, 5, 1, true)?,
            ),
        ]);
        let (users, statuses) = (HashMap::new(), HashMap::new());
        let ctx_normal = SidebarBuildContext {
            me_id: None,
            channels: &channels,
            members: &members,
            categories: &[],
            category_order: &[],
            users: &users,
            statuses: &statuses,
            show_unread_section: false,
        };
        assert_eq!(
            unread_channel_ids_in_section(SECTION_CHANNELS, &ctx_normal),
            vec![ch_unread.id]
        );
        assert_eq!(
            unread_channel_ids_in_section(SECTION_MUTED, &ctx_normal),
            vec![ch_muted_mention.id]
        );

        let ctx_unreads = SidebarBuildContext {
            show_unread_section: true,
            ..ctx_normal
        };
        let lifted = unread_channel_ids_in_section(SECTION_UNREADS, &ctx_unreads);
        assert_eq!(lifted.len(), 2);
        assert!(lifted.contains(&ch_unread.id) && lifted.contains(&ch_muted_mention.id));
        Ok(())
    }

    #[test]
    fn optimistic_category_state_helpers_update_delete_and_reorder() {
        let mut cats = vec![sample_cat("c1", "custom", "Old", vec![Uuid::from_u128(1)])];
        let mut order = vec!["c1".to_owned()];

        apply_confirmed_categories_update(
            &mut cats,
            vec![
                sample_cat("c1", "custom", "Renamed", vec![]),
                sample_cat("c2", "custom", "New", vec![]),
            ],
        );
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[0].display_name, "Renamed");
        assert_eq!(cats[0].channel_ids, Vec::<Uuid>::new());
        assert_eq!(cats[1].id, "c2");

        apply_confirmed_category_order(&mut order, vec!["c2".to_owned(), "c1".to_owned()]);
        assert_eq!(order, vec!["c2".to_owned(), "c1".to_owned()]);

        assert!(apply_confirmed_category_delete(&mut cats, &mut order, "c1"));
        assert!(!apply_confirmed_category_delete(
            &mut cats, &mut order, "c1"
        ));
        assert_eq!(cats.len(), 1);
        assert_eq!(order, vec!["c2".to_owned()]);
    }

    #[test]
    fn resolve_move_target_matches_standard_aliases_and_custom_names()
    -> Result<(), serde_json::Error> {
        let pub_ch = sample_channel(10, "O", "General")?;
        let dm_ch = sample_channel(11, "D", "Alice")?;
        let cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![]),
            sample_cat("c1", "custom", "Project Alpha", vec![]),
            sample_cat("ch", "channels", "Channels", vec![pub_ch.id]),
            sample_cat("dm", "direct_messages", "Direct Messages", vec![dm_ch.id]),
        ];
        let order: Vec<String> = cats.iter().map(|c| c.id.clone()).collect();

        let pub_targets = eligible_move_targets(&pub_ch, &cats, &order);
        assert_eq!(resolve_move_target(&pub_targets, "   "), None);
        for (query, expected) in [
            ("FAV", "fav"),
            ("favorites", "fav"),
            ("channels", "ch"),
            ("project alpha", "c1"),
            ("alpha", "c1"),
        ] {
            assert_eq!(
                resolve_move_target(&pub_targets, query).map(|t| t.category_id.as_str()),
                Some(expected)
            );
        }
        assert_eq!(resolve_move_target(&pub_targets, "dms"), None);

        let dm_targets = eligible_move_targets(&dm_ch, &cats, &order);
        assert_eq!(
            resolve_move_target(&dm_targets, "dms").map(|t| t.category_id.as_str()),
            Some("dm")
        );
        assert_eq!(
            resolve_move_target(&dm_targets, "direct_messages").map(|t| t.category_id.as_str()),
            Some("dm")
        );
        Ok(())
    }

    #[test]
    fn apply_optimistic_categories_update_mutates_matching_categories_in_place()
    -> Result<(), serde_json::Error> {
        let uid = Uuid::from_u128(1);
        let tid = Uuid::from_u128(2);
        let ch = sample_channel(10, "O", "General")?;
        let mut cats = vec![
            sample_cat("fav", "favorites", "Favorites", vec![]),
            sample_cat("ch", "channels", "Channels", vec![ch.id]),
        ];
        let updates = plan_favorite_toggle(&ch, &cats, uid, tid).unwrap_or_default();
        apply_optimistic_categories_update(&mut cats, &updates);
        assert_eq!(cats[0].channel_ids, vec![ch.id]);
        assert_eq!(cats[1].channel_ids, Vec::<Uuid>::new());
        Ok(())
    }
}
