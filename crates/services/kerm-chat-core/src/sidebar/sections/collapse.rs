//! Sidebar section collapse state transitions and confirmed server category updates.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::channel::ChannelCategory;

use super::{SECTION_MUTED, category_matches_section_id};
use crate::domain::MutedVisibility;

/// Server-backed category whose `collapsed` flag was optimistically updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryCollapseChange {
    /// Server category ID (`ChannelCategory::id`).
    pub category_id: String,
    /// Previous `collapsed` value before the optimistic update (for rollback on error).
    pub previous_collapsed: bool,
}

/// Mutable sidebar collapse and pagination state updated by [`set_section_collapsed`].
#[derive(Debug)]
pub struct SectionCollapseState<
    'a,
    S1 = std::collections::hash_map::RandomState,
    S2 = std::collections::hash_map::RandomState,
> {
    /// Visibility state for the synthetic muted-channels section.
    pub muted_visibility: &'a mut MutedVisibility,
    /// Server-backed sidebar categories.
    pub categories: &'a mut [ChannelCategory],
    /// Ephemeral collapsed section IDs for synthetic fallback sections.
    pub ephemeral_collapsed: &'a mut HashSet<String, S1>,
    /// Per-section progressive pagination visible limits.
    pub section_limits: &'a mut HashMap<String, usize, S2>,
}

/// Returns `true` when `section_id` is currently collapsed.
///
/// Consults `muted_visibility` for `SECTION_MUTED`, `ChannelCategory::collapsed` for
/// server-backed categories, and `ephemeral_collapsed` for synthetic fallback sections.
#[must_use]
pub fn is_section_collapsed<S: BuildHasher>(
    section_id: &str,
    muted_visibility: MutedVisibility,
    categories: &[ChannelCategory],
    ephemeral_collapsed: &HashSet<String, S>,
) -> bool {
    if section_id == SECTION_MUTED {
        return muted_visibility != MutedVisibility::Expanded;
    }
    if let Some(cat) = categories
        .iter()
        .find(|cat| category_matches_section_id(cat, section_id))
    {
        return cat.collapsed;
    }
    ephemeral_collapsed.contains(section_id)
}

/// Applies a collapse state transition to `section_id`, resetting any progressive pagination
/// limit when collapsing causes a state change.
///
/// Returns `(changed, server_change)`, where `server_change` is `Some` when a server-backed
/// [`ChannelCategory`] was updated and should be synced remotely.
pub fn set_section_collapsed<S1: BuildHasher, S2: BuildHasher>(
    state: &mut SectionCollapseState<'_, S1, S2>,
    section_id: &str,
    collapsed: bool,
) -> (bool, Option<CategoryCollapseChange>) {
    let (changed, server_change) = if section_id == SECTION_MUTED {
        (state.muted_visibility.set_collapsed(collapsed), None)
    } else if let Some(cat) = state
        .categories
        .iter_mut()
        .find(|cat| category_matches_section_id(cat, section_id))
    {
        if cat.collapsed == collapsed {
            (false, None)
        } else {
            let previous_collapsed = cat.collapsed;
            let category_id = cat.id.clone();
            cat.collapsed = collapsed;
            (
                true,
                Some(CategoryCollapseChange {
                    category_id,
                    previous_collapsed,
                }),
            )
        }
    } else {
        let changed = if collapsed {
            state.ephemeral_collapsed.insert(section_id.to_owned())
        } else {
            state.ephemeral_collapsed.remove(section_id)
        };
        (changed, None)
    };
    if changed && collapsed {
        state.section_limits.remove(section_id);
    }
    (changed, server_change)
}

/// Applies a server-confirmed [`ChannelCategory`] update (`display_name`, `sorting`, `muted`,
/// `collapsed`, and non-empty `channel_ids`) to the matching category in `categories`.
///
/// Returns `true` when a matching category was found and updated.
pub fn apply_confirmed_category_update(
    categories: &mut [ChannelCategory],
    updated: ChannelCategory,
) -> bool {
    let Some(existing) = categories.iter_mut().find(|c| c.id == updated.id) else {
        return false;
    };
    existing.display_name = updated.display_name;
    existing.sorting = updated.sorting;
    existing.muted = updated.muted;
    existing.collapsed = updated.collapsed;
    if !updated.channel_ids.is_empty() {
        existing.channel_ids = updated.channel_ids;
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use kerm_chat_api::models::channel::ChannelCategory;
    use uuid::Uuid;

    use super::{
        CategoryCollapseChange, SectionCollapseState, apply_confirmed_category_update,
        is_section_collapsed, set_section_collapsed,
    };
    use crate::{
        domain::MutedVisibility,
        sidebar::sections::{
            SECTION_CHANNELS, SECTION_FAVORITES, SECTION_MUTED, custom_section_id,
        },
    };

    #[test]
    fn is_section_collapsed_checks_muted_categories_and_ephemeral_fallback()
    -> Result<(), serde_json::Error> {
        let categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "fav-cat-id", "type": "favorites", "display_name": "Favorites", "collapsed": true, "channel_ids": []},
            {"id": "custom-1", "type": "custom", "display_name": "Custom", "collapsed": false, "channel_ids": []}
        ]))?;
        let ephemeral = HashSet::from([SECTION_CHANNELS.to_owned()]);
        let check = |id: &str, vis| is_section_collapsed(id, vis, &categories, &ephemeral);

        assert!(check(SECTION_MUTED, MutedVisibility::Hidden));
        assert!(check(SECTION_MUTED, MutedVisibility::Collapsed));
        assert!(!check(SECTION_MUTED, MutedVisibility::Expanded));

        assert!(check(SECTION_FAVORITES, MutedVisibility::Expanded));
        assert!(!check(
            &custom_section_id("custom-1"),
            MutedVisibility::Expanded
        ));

        assert!(check(SECTION_CHANNELS, MutedVisibility::Expanded));
        assert!(!check("unknown-section", MutedVisibility::Expanded));
        Ok(())
    }

    #[test]
    fn set_section_collapsed_handles_muted_section_and_limit_reset() {
        let mut muted_visibility = MutedVisibility::Collapsed;
        let mut categories = Vec::new();
        let mut ephemeral = HashSet::new();
        let mut limits = HashMap::from([(SECTION_MUTED.to_owned(), 35)]);
        let mut state = SectionCollapseState {
            muted_visibility: &mut muted_visibility,
            categories: &mut categories,
            ephemeral_collapsed: &mut ephemeral,
            section_limits: &mut limits,
        };

        // Already collapsed -> no-op, limit preserved.
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_MUTED, true),
            (false, None)
        );
        assert_eq!(state.section_limits.get(SECTION_MUTED), Some(&35));

        // Expand -> changed, limit preserved.
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_MUTED, false),
            (true, None)
        );
        assert_eq!(*state.muted_visibility, MutedVisibility::Expanded);
        assert_eq!(state.section_limits.get(SECTION_MUTED), Some(&35));

        // Collapse -> changed, limit cleared.
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_MUTED, true),
            (true, None)
        );
        assert_eq!(*state.muted_visibility, MutedVisibility::Collapsed);
        assert!(!state.section_limits.contains_key(SECTION_MUTED));
    }

    #[test]
    fn set_section_collapsed_handles_server_categories_and_idempotency()
    -> Result<(), serde_json::Error> {
        let mut muted_visibility = MutedVisibility::Collapsed;
        let mut categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "fav-1", "type": "favorites", "display_name": "Favorites", "collapsed": false, "channel_ids": []},
            {"id": "custom-1", "type": "custom", "display_name": "Custom", "collapsed": true, "channel_ids": []}
        ]))?;
        let custom_id = custom_section_id("custom-1");
        let mut ephemeral = HashSet::new();
        let mut limits =
            HashMap::from([(SECTION_FAVORITES.to_owned(), 35), (custom_id.clone(), 40)]);
        let mut state = SectionCollapseState {
            muted_visibility: &mut muted_visibility,
            categories: &mut categories,
            ephemeral_collapsed: &mut ephemeral,
            section_limits: &mut limits,
        };

        assert_eq!(
            set_section_collapsed(&mut state, SECTION_FAVORITES, true),
            (
                true,
                Some(CategoryCollapseChange {
                    category_id: "fav-1".to_owned(),
                    previous_collapsed: false,
                })
            )
        );
        assert!(state.categories[0].collapsed);
        assert!(!state.section_limits.contains_key(SECTION_FAVORITES));
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_FAVORITES, true),
            (false, None)
        );

        assert_eq!(
            set_section_collapsed(&mut state, &custom_id, false),
            (
                true,
                Some(CategoryCollapseChange {
                    category_id: "custom-1".to_owned(),
                    previous_collapsed: true,
                })
            )
        );
        assert!(!state.categories[1].collapsed);
        assert_eq!(state.section_limits.get(&custom_id), Some(&40));
        Ok(())
    }

    #[test]
    fn set_section_collapsed_handles_ephemeral_fallback_sections() {
        let mut muted_visibility = MutedVisibility::Collapsed;
        let mut categories = Vec::new();
        let mut ephemeral = HashSet::new();
        let mut limits = HashMap::from([(SECTION_CHANNELS.to_owned(), 35)]);
        let mut state = SectionCollapseState {
            muted_visibility: &mut muted_visibility,
            categories: &mut categories,
            ephemeral_collapsed: &mut ephemeral,
            section_limits: &mut limits,
        };

        assert_eq!(
            set_section_collapsed(&mut state, SECTION_CHANNELS, true),
            (true, None)
        );
        assert!(state.ephemeral_collapsed.contains(SECTION_CHANNELS));
        assert!(!state.section_limits.contains_key(SECTION_CHANNELS));
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_CHANNELS, true),
            (false, None)
        );
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_CHANNELS, false),
            (true, None)
        );
        assert!(!state.ephemeral_collapsed.contains(SECTION_CHANNELS));
        assert_eq!(
            set_section_collapsed(&mut state, SECTION_CHANNELS, false),
            (false, None)
        );
    }

    #[test]
    fn apply_confirmed_category_update_handles_matching_empty_ids_and_unknown()
    -> Result<(), serde_json::Error> {
        let ch_a = Uuid::from_u128(1);
        let ch_b = Uuid::from_u128(2);
        let mut categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "cat-1", "type": "custom", "display_name": "Ops", "muted": false, "collapsed": false, "channel_ids": [ch_a]}
        ]))?;

        // Empty channel_ids preserves existing channel_ids while updating muted & collapsed.
        let update_empty_ids: ChannelCategory = serde_json::from_value(serde_json::json!({
            "id": "cat-1", "type": "custom", "display_name": "Ops", "muted": true, "collapsed": true, "channel_ids": []
        }))?;
        assert!(apply_confirmed_category_update(
            &mut categories,
            update_empty_ids
        ));
        assert!(categories[0].muted);
        assert!(categories[0].collapsed);
        assert_eq!(categories[0].channel_ids, vec![ch_a]);

        // Non-empty channel_ids replaces existing channel_ids.
        let update_with_ids: ChannelCategory = serde_json::from_value(serde_json::json!({
            "id": "cat-1", "type": "custom", "display_name": "Ops", "muted": false, "collapsed": false, "channel_ids": [ch_b]
        }))?;
        assert!(apply_confirmed_category_update(
            &mut categories,
            update_with_ids
        ));
        assert!(!categories[0].muted);
        assert!(!categories[0].collapsed);
        assert_eq!(categories[0].channel_ids, vec![ch_b]);

        // Unknown category ID returns false without mutating existing categories.
        let unknown: ChannelCategory = serde_json::from_value(serde_json::json!({
            "id": "cat-missing", "type": "custom", "display_name": "Other", "muted": true, "collapsed": true, "channel_ids": [ch_a]
        }))?;
        assert!(!apply_confirmed_category_update(&mut categories, unknown));
        assert_eq!(categories[0].channel_ids, vec![ch_b]);
        Ok(())
    }
}
