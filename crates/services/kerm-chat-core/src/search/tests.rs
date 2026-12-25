use std::collections::BTreeMap;

use jiff::civil::date;
use kerm_chat_api::{
    FileSearchResults, PostSearchResults,
    models::{
        channel::Channel,
        post::{FileInfo, Post},
        user::{CurrentUser, User},
    },
};
use serde_json::json;
use uuid::Uuid;

use super::{
    FileSearchPageOutcome, FileTypeFilter, PostSearchPageOutcome, build_recent_mentions_query,
    complete_search_operator, extract_highlight_terms, merge_file_search_page,
    merge_post_search_page,
};
use crate::loader::SEARCH_PAGE_SIZE;

fn sample_file(name: &str, extension: Option<&str>, mime_type: Option<&str>) -> FileInfo {
    FileInfo {
        id: "f1".to_owned(),
        name: name.to_owned(),
        extension: extension.map(str::to_owned),
        size: Some(1024),
        mime_type: mime_type.map(str::to_owned),
        has_preview_image: false,
        width: None,
        height: None,
        duration: None,
        transcript: None,
        post_id: None,
        channel_id: None,
        user_id: None,
        create_at: 0,
    }
}

fn sample_user(
    id: u128,
    username: &str,
    first_name: Option<&str>,
) -> Result<User, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "username": username,
        "first_name": first_name
    }))
}

fn sample_channel(
    id: u128,
    kind: &str,
    name: &str,
    display: &str,
) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(999),
        "type": kind,
        "name": name,
        "display_name": display
    }))
}

#[test]
fn file_type_filter_cycles_forward_and_backward() {
    let mut current = FileTypeFilter::All;
    let mut forward = Vec::new();
    for _ in 0..FileTypeFilter::ALL.len() {
        forward.push(current);
        current = current.next();
    }
    assert_eq!(forward.as_slice(), FileTypeFilter::ALL);
    assert_eq!(current, FileTypeFilter::All);

    let mut backward = Vec::new();
    for _ in 0..FileTypeFilter::ALL.len() {
        current = current.prev();
        backward.push(current);
    }
    backward.reverse();
    assert_eq!(backward.as_slice(), FileTypeFilter::ALL);
}

#[test]
fn file_type_filter_matches_expected_categories() {
    let pdf = sample_file("spec.pdf", Some("pdf"), Some("application/pdf"));
    let sheet = sample_file("budget.xlsx", Some("xlsx"), None);
    let csv = sample_file("export.csv", None, Some("text/csv"));
    let deck = sample_file("roadmap.pptx", Some("pptx"), None);
    let code = sample_file("main.rs", Some("rs"), Some("application/octet-stream"));
    let dockerfile = sample_file("Dockerfile", None, None);
    let image = sample_file("diagram.png", Some("png"), Some("image/png"));
    let audio = sample_file("voice.ogg", Some("ogg"), Some("audio/ogg"));
    let video = sample_file("demo.mp4", Some("mp4"), Some("video/mp4"));

    for file in [
        &pdf,
        &sheet,
        &csv,
        &deck,
        &code,
        &dockerfile,
        &image,
        &audio,
        &video,
    ] {
        assert!(FileTypeFilter::All.matches(file));
    }
    assert!(FileTypeFilter::Documents.matches(&pdf));
    assert!(!FileTypeFilter::Documents.matches(&sheet));
    assert!(FileTypeFilter::Spreadsheets.matches(&sheet));
    assert!(FileTypeFilter::Spreadsheets.matches(&csv));
    assert!(FileTypeFilter::Presentations.matches(&deck));
    assert!(FileTypeFilter::Code.matches(&code));
    assert!(FileTypeFilter::Code.matches(&dockerfile));
    assert!(FileTypeFilter::Images.matches(&image));
    assert!(FileTypeFilter::Audio.matches(&audio));
    assert!(FileTypeFilter::Video.matches(&video));
    assert!(!FileTypeFilter::Video.matches(&audio));
}

#[test]
fn file_type_filter_matches_mixed_case_mime_prefixes_without_extension() {
    let upper_img = sample_file("blob", None, Some("IMAGE/SVG+XML"));
    let mixed_audio = sample_file("clip", None, Some("Audio/MPEG"));
    let upper_video = sample_file("stream", None, Some("VIDEO/MP4"));

    assert!(FileTypeFilter::Images.matches(&upper_img));
    assert!(FileTypeFilter::Audio.matches(&mixed_audio));
    assert!(FileTypeFilter::Video.matches(&upper_video));
    assert!(!FileTypeFilter::Audio.matches(&upper_video));
}

#[test]
fn extract_highlight_terms_prefers_server_matches_and_parses_query_fallback() {
    let server = vec![
        "Deploy".to_owned(),
        "deploy".to_owned(),
        "  ".to_owned(),
        "v2".to_owned(),
    ];
    assert_eq!(
        extract_highlight_terms("ignored query", Some(&server)),
        vec!["Deploy", "v2"]
    );

    // Empty server matches fall back to parsing the query.
    let empty: Vec<String> = Vec::new();
    assert_eq!(
        extract_highlight_terms(
            r#"from:alice in:general in:"town square" -excluded -"no match" "hello world" dep* DEPLOY before:2026-01-01 ext:pdf"#,
            Some(&empty),
        ),
        vec!["hello world", "dep", "DEPLOY"]
    );
    assert_eq!(
        extract_highlight_terms("foo FOO *bar* ***", None),
        vec!["foo", "bar"]
    );
}

#[test]
fn build_recent_mentions_query_combines_notify_props_username_and_first_name()
-> Result<(), serde_json::Error> {
    let user: CurrentUser = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "user_id": 42,
        "username": "alice",
        "first_name": "Alice Marie",
        "notify_props": {
            "mention_keys": "ops-alert, @ALICE, release team, ",
            "first_name": "true"
        }
    }))?;
    assert_eq!(
        build_recent_mentions_query(&user),
        r#"ops-alert @ALICE "release team" alice "Alice Marie""#
    );

    let without_first: CurrentUser = serde_json::from_value(json!({
        "id": Uuid::from_u128(2),
        "user_id": 43,
        "username": "bob",
        "first_name": "Robert",
        "notify_props": []
    }))?;
    assert_eq!(build_recent_mentions_query(&without_first), "@bob bob");
    Ok(())
}

#[test]
fn complete_search_operator_handles_prefixes_users_and_channels() -> Result<(), serde_json::Error> {
    let alice = sample_user(1, "alice", Some("Alice"))?;
    let all_named = sample_user(2, "alberto", Some("Alberto"))?;
    let users = [&alice, &all_named];

    let general = sample_channel(10, "O", "general", "General")?;
    let secret = sample_channel(11, "P", "secret-ops", "Secret Ops")?;
    let dm = sample_channel(12, "D", "dm-1", "DM")?;
    let channels = [&general, &secret, &dm];
    let today = date(2026, 12, 24);

    assert!(complete_search_operator("f", 1, &users, &channels, today).is_none());
    let op_match = complete_search_operator("fr", 2, &users, &channels, today);
    assert!(op_match.as_ref().is_some_and(|c| {
        c.token_start == 0
            && c.token_end == 2
            && c.candidates.len() == 1
            && c.candidates[0].insert == "from:"
    }));

    let from_match = complete_search_operator("deploy from:al", 14, &users, &channels, today);
    assert!(from_match.as_ref().is_some_and(|c| {
        c.token_start == 7
            && c.token_end == 14
            && c.candidates.iter().any(|item| item.insert == "from:alice ")
            && !c
                .candidates
                .iter()
                .any(|item| item.insert.contains("from:all "))
    }));

    let in_match = complete_search_operator("in:sec", 6, &users, &channels, today);
    assert!(in_match.as_ref().is_some_and(|c| {
        c.candidates.len() == 1 && c.candidates[0].insert == "in:secret-ops "
    }));
    let ch_match = complete_search_operator("channel:gen", 11, &users, &channels, today);
    assert!(ch_match.as_ref().is_some_and(|c| {
        c.candidates.len() == 1 && c.candidates[0].insert == "channel:general "
    }));
    Ok(())
}

#[test]
fn complete_search_operator_handles_dates_and_extensions() {
    let today = date(2026, 12, 24);
    let date_match = complete_search_operator("before:", 7, &[], &[], today);
    let inserts: Vec<String> =
        date_match.map_or_default(|c| c.candidates.into_iter().map(|item| item.insert).collect());
    assert_eq!(
        inserts,
        vec![
            "before:2026-12-24 ",
            "before:2026-12-23 ",
            "before:2026-12-17 ",
            "before:2026-11-24 ",
        ]
    );

    let ext_match = complete_search_operator("ext:p", 5, &[], &[], today);
    let ext_inserts: Vec<String> =
        ext_match.map_or_default(|c| c.candidates.into_iter().map(|item| item.insert).collect());
    assert_eq!(ext_inserts, vec!["ext:pdf ", "ext:png ", "ext:pptx "]);
}

fn sample_post(id: u128, message: &str) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": Uuid::from_u128(100),
        "user_id": Uuid::from_u128(200),
        "message": message,
        "create_at": 1_700_000_000_000_u64
    }))
}

fn sample_file_with_id(id: &str, name: &str) -> FileInfo {
    let mut file = sample_file(name, None, None);
    file.id = id.to_owned();
    file
}

fn make_post_page(
    items: Vec<Post>,
    matches: BTreeMap<Uuid, Vec<String>>,
    has_next: bool,
    next_post_id: Option<Uuid>,
    has_limitation: bool,
) -> PostSearchResults {
    let order = items.iter().map(|p| p.id).collect();
    let posts: BTreeMap<Uuid, Post> = items.into_iter().map(|p| (p.id, p)).collect();
    PostSearchResults {
        order,
        posts,
        matches,
        next_post_id,
        prev_post_id: None,
        has_next,
        has_limitation,
    }
}

fn make_file_page(
    items: Vec<FileInfo>,
    next_file_info_id: Option<&str>,
    has_limitation: bool,
) -> FileSearchResults {
    let order = items.iter().map(|f| f.id.clone()).collect();
    let file_infos: BTreeMap<String, FileInfo> =
        items.into_iter().map(|f| (f.id.clone(), f)).collect();
    FileSearchResults {
        order,
        file_infos,
        next_file_info_id: next_file_info_id.map(str::to_owned),
        prev_file_info_id: None,
        has_limitation,
    }
}

#[test]
fn merge_post_search_page_resets_on_page_zero() -> Result<(), serde_json::Error> {
    let p1 = sample_post(1, "first")?;
    let p2 = sample_post(2, "second")?;
    let mut posts = vec![sample_post(99, "stale")?];
    let mut matches = BTreeMap::from([(Uuid::from_u128(99), vec!["stale".to_owned()])]);
    let mut has_limitation = true;

    let page0 = make_post_page(
        vec![p1.clone(), p2.clone()],
        BTreeMap::from([(p1.id, vec!["first".to_owned()])]),
        true,
        None,
        false,
    );
    let out0 = merge_post_search_page(&mut posts, &mut matches, &mut has_limitation, 0, page0);
    assert_eq!(out0.appended, 2);
    assert!(out0.has_more);
    let ids: Vec<Uuid> = posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![p1.id, p2.id]);
    assert_eq!(matches.get(&p1.id), Some(&vec!["first".to_owned()]));
    assert!(!matches.contains_key(&Uuid::from_u128(99)));
    assert!(!has_limitation);
    Ok(())
}

#[test]
fn merge_post_search_page_appends_dedups_and_accumulates_limitation()
-> Result<(), serde_json::Error> {
    let p1 = sample_post(1, "first")?;
    let p2 = sample_post(2, "second")?;
    let p3 = sample_post(3, "third")?;
    let mut posts = vec![p1.clone(), p2.clone()];
    let mut matches = BTreeMap::from([(p1.id, vec!["first".to_owned()])]);
    let mut has_limitation = false;

    let page1 = make_post_page(
        vec![p2.clone(), p3.clone()],
        BTreeMap::from([
            (p2.id, vec!["ignored".to_owned()]),
            (p3.id, vec!["third".to_owned()]),
        ]),
        false,
        Some(Uuid::from_u128(4)),
        true,
    );
    let out1 = merge_post_search_page(&mut posts, &mut matches, &mut has_limitation, 1, page1);
    assert_eq!(out1.appended, 1);
    assert!(out1.has_more);
    let ids: Vec<Uuid> = posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![p1.id, p2.id, p3.id]);
    assert!(!matches.contains_key(&p2.id));
    assert_eq!(matches.get(&p3.id), Some(&vec!["third".to_owned()]));
    assert!(has_limitation);
    Ok(())
}

#[test]
fn merge_post_search_page_has_more_edge_cases() -> Result<(), serde_json::Error> {
    let p1 = sample_post(1, "first")?;
    let mut posts = vec![p1.clone()];
    let mut matches = BTreeMap::new();
    let mut has_limitation = true;

    // Duplicate-only page forces has_more = false even when has_next is true,
    // and preserves OR-accumulated has_limitation.
    let dup_page = make_post_page(vec![p1], BTreeMap::new(), true, None, false);
    assert_eq!(
        merge_post_search_page(&mut posts, &mut matches, &mut has_limitation, 1, dup_page),
        PostSearchPageOutcome {
            appended: 0,
            has_more: false
        }
    );
    assert!(has_limitation);

    // Full page of SEARCH_PAGE_SIZE items yields has_more = true even without explicit flags.
    let full_items: Vec<Post> = (10..10 + u128::from(SEARCH_PAGE_SIZE))
        .map(|i| sample_post(i, "msg"))
        .collect::<Result<_, _>>()?;
    let full_page = make_post_page(full_items, BTreeMap::new(), false, None, false);
    assert_eq!(
        merge_post_search_page(&mut posts, &mut matches, &mut has_limitation, 0, full_page),
        PostSearchPageOutcome {
            appended: usize::from(SEARCH_PAGE_SIZE),
            has_more: true
        }
    );
    Ok(())
}

#[test]
fn merge_file_search_page_resets_appends_and_dedups() {
    let f1 = sample_file_with_id("f1", "one.txt");
    let f2 = sample_file_with_id("f2", "two.txt");
    let f3 = sample_file_with_id("f3", "three.txt");

    let mut files = vec![sample_file_with_id("stale", "stale.txt")];
    let mut has_limitation = true;

    let page0 = make_file_page(vec![f1, f2.clone()], Some("f3"), false);
    let out0 = merge_file_search_page(&mut files, &mut has_limitation, 0, page0);
    assert_eq!(
        out0,
        FileSearchPageOutcome {
            appended: 2,
            has_more: true
        }
    );
    assert_eq!(
        files.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        vec!["f1", "f2"]
    );
    assert!(!has_limitation);

    // Page 1 deduplicates f2, appends f3, OR-accumulates has_limitation.
    let page1 = make_file_page(vec![f2, f3], None, true);
    let out1 = merge_file_search_page(&mut files, &mut has_limitation, 1, page1);
    assert_eq!(
        out1,
        FileSearchPageOutcome {
            appended: 1,
            has_more: false
        }
    );
    assert_eq!(
        files.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        vec!["f1", "f2", "f3"]
    );
    assert!(has_limitation);
}

#[test]
fn merge_file_search_page_has_more_edge_cases() {
    let f1 = sample_file_with_id("f1", "one.txt");
    let mut files = vec![f1.clone()];
    let mut has_limitation = true;

    // Duplicate-only page forces has_more = false even with next_file_info_id set.
    let dup_page = make_file_page(vec![f1], Some("f2"), false);
    assert_eq!(
        merge_file_search_page(&mut files, &mut has_limitation, 1, dup_page),
        FileSearchPageOutcome {
            appended: 0,
            has_more: false
        }
    );
    assert!(has_limitation);

    // Full page of SEARCH_PAGE_SIZE items yields has_more = true without next_file_info_id.
    let full_items: Vec<FileInfo> = (0..usize::from(SEARCH_PAGE_SIZE))
        .map(|i| sample_file_with_id(&format!("full-{i}"), "f.txt"))
        .collect();
    let full_page = make_file_page(full_items, None, false);
    assert_eq!(
        merge_file_search_page(&mut files, &mut has_limitation, 0, full_page),
        FileSearchPageOutcome {
            appended: usize::from(SEARCH_PAGE_SIZE),
            has_more: true
        }
    );
}
