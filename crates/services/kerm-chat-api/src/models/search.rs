//! Post and file search response models.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use super::post::{FileInfo, Post, PostList};
use crate::quirks::{
    empty_array_or_map, has_limitation, null_or_default, optional_non_empty_string, optional_uuid,
};

/// Paginated post search results returned by `POST /api/v4/teams/{team_id}/posts/search`.
#[derive(Debug, Clone, Deserialize)]
pub struct PostSearchResults {
    /// Ordered matching post UUIDs (typically newest-first from the server).
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<Uuid>,
    /// Post map keyed by UUID (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub posts: BTreeMap<Uuid, Post>,
    /// Cursor UUID pointing to older posts beyond the tail of `order`.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub next_post_id: Option<Uuid>,
    /// Cursor UUID pointing to newer posts beyond the head of `order`.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub prev_post_id: Option<Uuid>,
    /// Whether more pages exist.
    #[serde(default, deserialize_with = "null_or_default")]
    pub has_next: bool,
    /// Whether history is truncated by the workspace's kSuite plan limit.
    #[serde(default, deserialize_with = "has_limitation")]
    pub has_limitation: bool,
    /// Matched highlight terms per post UUID (handles PHP empty array `[]` and Go `null` slices).
    #[serde(default, deserialize_with = "deserialize_matches")]
    pub matches: BTreeMap<Uuid, Vec<String>>,
}

impl PostSearchResults {
    /// Converts this search response into a [`PostList`], discarding per-post highlight matches.
    #[must_use]
    pub fn into_post_list(self) -> PostList {
        let Self {
            order,
            posts,
            next_post_id,
            prev_post_id,
            has_next,
            has_limitation,
            matches: _,
        } = self;
        PostList {
            order,
            posts,
            next_post_id,
            prev_post_id,
            has_next,
            has_limitation,
        }
    }
}

/// Paginated file search results returned by `POST /api/v4/teams/{team_id}/files/search`.
#[derive(Debug, Clone, Deserialize)]
pub struct FileSearchResults {
    /// Ordered matching file IDs.
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<String>,
    /// File metadata map keyed by file ID (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub file_infos: BTreeMap<String, FileInfo>,
    /// Cursor file ID pointing to the next page, if any (`""` coerces to `None`).
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub next_file_info_id: Option<String>,
    /// Cursor file ID pointing to the previous page, if any (`""` coerces to `None`).
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub prev_file_info_id: Option<String>,
    /// Whether file search history is truncated by the workspace's kSuite plan limit.
    #[serde(default, deserialize_with = "has_limitation")]
    pub has_limitation: bool,
}

fn deserialize_matches<'de, D>(deserializer: D) -> Result<BTreeMap<Uuid, Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw: BTreeMap<Uuid, Option<Vec<String>>> = empty_array_or_map(deserializer)?;
    Ok(raw
        .into_iter()
        .map(|(post_id, terms)| (post_id, terms.unwrap_or_default()))
        .collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{FileSearchResults, PostSearchResults};

    #[test]
    fn post_search_results_deserializes_matches_and_php_empty_arrays()
    -> Result<(), serde_json::Error> {
        let post_id = Uuid::from_u128(10);
        let ch_id = Uuid::from_u128(11);
        let user_id = Uuid::from_u128(12);

        let full: PostSearchResults = serde_json::from_value(json!({
            "order": [post_id],
            "posts": {
                post_id.to_string(): {
                    "id": post_id,
                    "channel_id": ch_id,
                    "user_id": user_id,
                    "message": "deploying release now",
                    "create_at": 1_765_026_000_000_u64
                }
            },
            "next_post_id": "",
            "prev_post_id": null,
            "has_next": true,
            "has_limitation": false,
            "matches": {
                post_id.to_string(): ["deploying", "release"]
            }
        }))?;
        assert_eq!(full.order, vec![post_id]);
        assert!(full.has_next);
        assert!(!full.has_limitation);
        assert_eq!(
            full.matches.get(&post_id),
            Some(&vec!["deploying".to_owned(), "release".to_owned()])
        );
        let post_list = full.into_post_list();
        assert_eq!(post_list.order, vec![post_id]);
        assert_eq!(post_list.posts.len(), 1);
        assert!(post_list.has_next);

        let empty_php: PostSearchResults = serde_json::from_value(json!({
            "order": [],
            "posts": [],
            "matches": [],
            "has_limitation": "2026-01-01"
        }))?;
        assert_eq!(empty_php.order, Vec::<Uuid>::new());
        assert!(empty_php.posts.is_empty());
        assert!(empty_php.matches.is_empty());
        assert!(empty_php.has_limitation);
        Ok(())
    }

    #[test]
    fn post_search_results_handles_null_match_entries_and_numeric_limitation()
    -> Result<(), serde_json::Error> {
        let post_id = Uuid::from_u128(10);
        let results: PostSearchResults = serde_json::from_value(json!({
            "order": [post_id],
            "posts": [],
            "matches": { post_id.to_string(): null },
            "has_limitation": 1
        }))?;
        assert!(results.has_limitation);
        assert_eq!(results.matches.get(&post_id), Some(&Vec::new()));
        Ok(())
    }

    #[test]
    fn file_search_results_deserializes_file_metadata_and_php_quirks()
    -> Result<(), serde_json::Error> {
        let post_id = Uuid::from_u128(20);
        let ch_id = Uuid::from_u128(21);
        let user_id = Uuid::from_u128(22);

        let full: FileSearchResults = serde_json::from_value(json!({
            "order": ["file-1"],
            "file_infos": {
                "file-1": {
                    "id": "file-1",
                    "name": "report.pdf",
                    "extension": "pdf",
                    "size": 4096,
                    "mime_type": "application/pdf",
                    "post_id": post_id,
                    "channel_id": ch_id,
                    "user_id": user_id,
                    "create_at": 1_765_026_123_000_u64
                }
            },
            "next_file_info_id": "file-2",
            "prev_file_info_id": null,
            "has_limitation": 1
        }))?;
        assert_eq!(full.order, vec!["file-1"]);
        assert_eq!(full.next_file_info_id.as_deref(), Some("file-2"));
        assert!(full.has_limitation);
        let info = full
            .file_infos
            .get("file-1")
            .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing file-1")))?;
        assert_eq!(info.post_id, Some(post_id));
        assert_eq!(info.channel_id, Some(ch_id));
        assert_eq!(info.user_id, Some(user_id));
        assert_eq!(info.create_at, 1_765_026_123_000);

        let empty_php: FileSearchResults = serde_json::from_value(json!({
            "order": null,
            "file_infos": [],
            "next_file_info_id": "",
            "prev_file_info_id": "  ",
            "has_limitation": "2026-01-01"
        }))?;
        assert_eq!(empty_php.order, Vec::<String>::new());
        assert!(empty_php.file_infos.is_empty());
        assert_eq!(empty_php.next_file_info_id, None);
        assert_eq!(empty_php.prev_file_info_id, None);
        assert!(empty_php.has_limitation);

        let zero_limit: FileSearchResults =
            serde_json::from_value(json!({"order": [], "file_infos": [], "has_limitation": 0}))?;
        assert!(!zero_limit.has_limitation);
        Ok(())
    }
}
