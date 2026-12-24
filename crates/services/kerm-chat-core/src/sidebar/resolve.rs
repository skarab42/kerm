//! Pure sidebar category and section query resolution for `/category move`, `/category sort`,
//! and `/category read`.

use std::cmp::Reverse;

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::channel::ChannelCategory;

use super::{SECTION_MUTED, SECTION_UNREADS, category_section_meta};
use crate::domain::SidebarSectionTitle;

/// Resolves a user-supplied category query against any slice of items exposing `(kind, display_name)`.
///
/// Matches standard category aliases (`"favorites"` / `"fav"`, `"channels"`, `"direct_messages"`
/// / `"dms"`) and display names case-insensitively, falling back to smart-case fuzzy matching.
pub(super) fn resolve_by_kind_and_name<'a, T>(
    items: &'a [T],
    raw_query: &str,
    fields: impl Fn(&T) -> (&str, &str),
) -> Option<&'a T> {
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
    if let Some(target_kind) = alias_kind
        && let Some(item) = items.iter().find(|it| fields(it).0 == target_kind)
    {
        return Some(item);
    }
    if let Some(exact) = items.iter().find(|it| {
        let (kind, name) = fields(it);
        name.to_lowercase() == lower || kind.eq_ignore_ascii_case(needle)
    }) {
        return Some(exact);
    }
    let query = FuzzyQuery::new(needle);
    let mut matcher = FuzzyMatcher::new();
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let (kind, name) = fields(item);
            let score = matcher.score_any(&[name, kind], &query)?;
            Some(((score, Reverse(idx)), item))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, item)| item)
}

/// Resolves a user-supplied query against server-backed [`ChannelCategory`] records.
#[must_use]
pub fn resolve_category_by_query<'a>(
    categories: &'a [ChannelCategory],
    raw_query: &str,
) -> Option<&'a ChannelCategory> {
    resolve_by_kind_and_name(categories, raw_query, |c| (&c.kind, &c.display_name))
}

/// Resolves a user-supplied query to any sidebar section (`unreads`, `muted`, standard categories,
/// or custom categories), returning `(section_id, SidebarSectionTitle)`.
#[must_use]
pub fn resolve_section_by_query(
    categories: &[ChannelCategory],
    raw_query: &str,
) -> Option<(String, SidebarSectionTitle)> {
    let needle = raw_query.trim();
    if needle.is_empty() {
        return None;
    }
    let lower = needle.to_lowercase();
    match lower.as_str() {
        "unreads" | "unread" => {
            return Some((SECTION_UNREADS.to_owned(), SidebarSectionTitle::Unreads));
        }
        "muted" => {
            return Some((SECTION_MUTED.to_owned(), SidebarSectionTitle::Muted));
        }
        _ => {}
    }
    if let Some(cat) = resolve_category_by_query(categories, needle)
        && let Some(meta) = category_section_meta(cat)
    {
        return Some(meta);
    }
    match lower.as_str() {
        "favorites" | "favorite" | "fav" => Some((
            super::SECTION_FAVORITES.to_owned(),
            SidebarSectionTitle::Favorites,
        )),
        "channels" | "channel" => Some((
            super::SECTION_CHANNELS.to_owned(),
            SidebarSectionTitle::Channels,
        )),
        "direct_messages" | "direct messages" | "dms" | "dm" => Some((
            super::SECTION_DIRECT_MESSAGES.to_owned(),
            SidebarSectionTitle::DirectMessages,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory};

    use super::{resolve_category_by_query, resolve_section_by_query};
    use crate::{
        domain::SidebarSectionTitle,
        sidebar::{
            SECTION_CHANNELS, SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, SECTION_MUTED,
            SECTION_UNREADS,
        },
    };

    fn cat(id: &str, kind: &str, name: &str) -> ChannelCategory {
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

    #[test]
    fn resolve_category_by_query_matches_aliases_exact_and_fuzzy() {
        let cats = vec![
            cat("fav_1", "favorites", "Favorites"),
            cat("c1", "custom", "Project Alpha"),
            cat("ch_1", "channels", "Channels"),
            cat("dm_1", "direct_messages", "Direct Messages"),
        ];
        assert_eq!(resolve_category_by_query(&cats, "   "), None);
        for (query, expected) in [
            ("fav", "fav_1"),
            ("FAVORITES", "fav_1"),
            ("channels", "ch_1"),
            ("dms", "dm_1"),
            ("direct messages", "dm_1"),
            ("project alpha", "c1"),
            ("alpha", "c1"),
        ] {
            assert_eq!(
                resolve_category_by_query(&cats, query).map(|c| c.id.as_str()),
                Some(expected),
                "query={query:?}"
            );
        }
        assert_eq!(resolve_category_by_query(&cats, "zzzzz"), None);
    }

    #[test]
    fn resolve_section_by_query_matches_synthetic_and_server_sections() {
        let cats = vec![
            cat("fav_1", "favorites", "Favorites"),
            cat("c1", "custom", "Ops & Alerts"),
            cat("ch_1", "channels", "Channels"),
            cat("dm_1", "direct_messages", "Direct Messages"),
        ];
        assert_eq!(
            resolve_section_by_query(&cats, "unreads"),
            Some((SECTION_UNREADS.to_owned(), SidebarSectionTitle::Unreads))
        );
        assert_eq!(
            resolve_section_by_query(&cats, "MUTED"),
            Some((SECTION_MUTED.to_owned(), SidebarSectionTitle::Muted))
        );
        assert_eq!(
            resolve_section_by_query(&cats, "fav"),
            Some((SECTION_FAVORITES.to_owned(), SidebarSectionTitle::Favorites))
        );
        assert_eq!(
            resolve_section_by_query(&cats, "ops"),
            Some((
                "cat:c1".to_owned(),
                SidebarSectionTitle::Custom("OPS & ALERTS".to_owned()),
            ))
        );
        assert_eq!(
            resolve_section_by_query(&[], "channels"),
            Some((SECTION_CHANNELS.to_owned(), SidebarSectionTitle::Channels))
        );
        assert_eq!(
            resolve_section_by_query(&[], "dms"),
            Some((
                SECTION_DIRECT_MESSAGES.to_owned(),
                SidebarSectionTitle::DirectMessages,
            ))
        );
        assert_eq!(resolve_section_by_query(&cats, "   "), None);
    }
}
