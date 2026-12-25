//! UI-agnostic paginated post and file search result merging helpers.

use std::collections::{BTreeMap, HashSet};

use kerm_chat_api::{
    FileSearchResults, PostSearchResults,
    models::post::{FileInfo, Post},
};
use uuid::Uuid;

use crate::{loader::SEARCH_PAGE_SIZE, lookup::ordered_posts_from_list};

/// Outcome returned by [`merge_post_search_page`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostSearchPageOutcome {
    /// Number of newly appended (deduplicated) posts from this page.
    pub appended: usize,
    /// Whether another page may be available from the server.
    pub has_more: bool,
}

/// Outcome returned by [`merge_file_search_page`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileSearchPageOutcome {
    /// Number of newly appended (deduplicated) files from this page.
    pub appended: usize,
    /// Whether another page may be available from the server.
    pub has_more: bool,
}

/// Merges a paginated [`PostSearchResults`] response into `posts`, `matches`, and `has_limitation`.
///
/// On `page == 0`, clears `posts` and `matches` and replaces `*has_limitation`. On subsequent
/// pages, appends only posts whose [`Post::id`] is not yet present, merges their server-provided
/// match terms, and OR-accumulates `*has_limitation`.
#[must_use]
pub fn merge_post_search_page(
    posts: &mut Vec<Post>,
    matches: &mut BTreeMap<Uuid, Vec<String>>,
    has_limitation: &mut bool,
    page: u32,
    mut results: PostSearchResults,
) -> PostSearchPageOutcome {
    let raw_order_len = results.order.len();
    let has_next_flag = results.has_next || results.next_post_id.is_some();
    let mut page_matches = std::mem::take(&mut results.matches);
    let post_list = results.into_post_list();
    let incoming = ordered_posts_from_list(&post_list);

    let mut existing: HashSet<Uuid> = if page == 0 {
        posts.clear();
        matches.clear();
        *has_limitation = post_list.has_limitation;
        HashSet::with_capacity(incoming.len())
    } else {
        *has_limitation |= post_list.has_limitation;
        posts.iter().map(|p| p.id).collect()
    };

    let mut appended = 0;
    for post in incoming {
        if existing.insert(post.id) {
            if let Some(terms) = page_matches.remove(&post.id) {
                matches.insert(post.id, terms);
            }
            posts.push(post);
            appended += 1;
        }
    }

    let has_more =
        appended > 0 && (has_next_flag || raw_order_len >= usize::from(SEARCH_PAGE_SIZE));
    PostSearchPageOutcome { appended, has_more }
}

/// Merges a paginated [`FileSearchResults`] response into `files` and `has_limitation`.
///
/// On `page == 0`, clears `files` and replaces `*has_limitation`. On subsequent pages, appends
/// only files whose [`FileInfo::id`] is not yet present and OR-accumulates `*has_limitation`.
#[must_use]
pub fn merge_file_search_page(
    files: &mut Vec<FileInfo>,
    has_limitation: &mut bool,
    page: u32,
    mut results: FileSearchResults,
) -> FileSearchPageOutcome {
    let raw_order_len = results.order.len();
    let has_next_cursor = results.next_file_info_id.is_some();

    let mut existing: HashSet<String> = if page == 0 {
        files.clear();
        *has_limitation = results.has_limitation;
        HashSet::with_capacity(raw_order_len)
    } else {
        *has_limitation |= results.has_limitation;
        files.iter().map(|f| f.id.clone()).collect()
    };

    let mut appended = 0;
    for file_id in results.order {
        if let Some(file) = results.file_infos.remove(&file_id)
            && existing.insert(file.id.clone())
        {
            files.push(file);
            appended += 1;
        }
    }

    let has_more =
        appended > 0 && (has_next_cursor || raw_order_len >= usize::from(SEARCH_PAGE_SIZE));
    FileSearchPageOutcome { appended, has_more }
}
