//! Unit tests for the Search modal's Files tab: search, pagination, filters, actions, and mouse.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::{
    FileSearchResults,
    models::{
        channel::Channel,
        post::FileInfo,
        server::Server,
        user::{CurrentUser, User},
    },
};
use kerm_chat_core::search::FileTypeFilter;
use kerm_tui::ThemePreset;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::{Action, Effect, MediaEffect, QueryEffect, SearchAction, reduce};
use crate::state::{AppState, LoadStatus, Overlay, SearchTab};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn make_file(
    id: &str,
    name: &str,
    (ext, mime): (Option<&str>, Option<&str>),
    (post_id, channel_id, user_id): (Option<Uuid>, Option<Uuid>, Option<Uuid>),
) -> FileInfo {
    FileInfo {
        id: id.to_owned(),
        name: name.to_owned(),
        extension: ext.map(str::to_owned),
        size: Some(4096),
        mime_type: mime.map(str::to_owned),
        has_preview_image: false,
        width: None,
        height: None,
        duration: None,
        transcript: None,
        post_id,
        channel_id,
        user_id,
        create_at: 1_700_000_000_000,
    }
}

fn file_results(
    files: Vec<FileInfo>,
    next_file_info_id: Option<&str>,
    has_limitation: bool,
) -> FileSearchResults {
    let order = files.iter().map(|f| f.id.clone()).collect();
    let file_infos = files.into_iter().map(|f| (f.id.clone(), f)).collect();
    FileSearchResults {
        order,
        file_infos,
        next_file_info_id: next_file_info_id.map(str::to_owned),
        prev_file_info_id: None,
        has_limitation,
    }
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(2)
    }))?;
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "user_id": 42,
        "username": "me",
        "email": "me@acme.test"
    }))?;
    let ch_gen = Uuid::from_u128(20);
    let channels: Vec<Channel> = serde_json::from_value(serde_json::json!([
        {"id": ch_gen, "team_id": Uuid::from_u128(2), "type": "O", "display_name": "General", "name": "general"}
    ]))?;
    state.servers = vec![server];
    state.me = Some(me);
    state.channels = channels;
    state.active_channel_id = Some(ch_gen);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_gen, Uuid::from_u128(11)))
}

fn dispatch_files_loaded(
    state: &mut AppState,
    request_id: u64,
    page: u32,
    results: FileSearchResults,
    users: Vec<User>,
) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Search(SearchAction::FilesLoaded {
            generation,
            request_id,
            page,
            results: Box::new(results),
            users,
        }),
    );
}

fn seed_files_page0(
    state: &mut AppState,
    ch_gen: Uuid,
    alice_id: Uuid,
    query: &str,
) -> Result<Vec<FileInfo>, Box<dyn std::error::Error>> {
    let _ = reduce(state, Action::Key(ctrl('f')));
    let _ = reduce(state, Action::Key(alt(KeyCode::Char('2'))));
    for ch in query.chars() {
        let _ = reduce(state, Action::Key(key(KeyCode::Char(ch))));
    }
    let fx = reduce(state, Action::Key(key(KeyCode::Enter)));
    let req0 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] if p.page == 0 => p.request_id,
        other => return Err(format!("expected page 0 SearchFiles, got {other:?}").into()),
    };
    let page0: Vec<FileInfo> = (0..20)
        .map(|i| {
            make_file(
                &format!("f-{i}"),
                &format!("{query}-{i}.txt"),
                (Some("txt"), Some("text/plain")),
                (None, Some(ch_gen), Some(alice_id)),
            )
        })
        .collect();
    dispatch_files_loaded(
        state,
        req0,
        0,
        file_results(page0.clone(), Some("f-20"), false),
        Vec::new(),
    );
    Ok(page0)
}

#[test]
fn tab_switch_between_messages_and_files_auto_searches_and_alt_1_2_3_jump()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    for ch in "report".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }

    let fx = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let req_id = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] if p.terms == "report" => p.request_id,
        other => return Err(format!("expected SearchFiles, got {other:?}").into()),
    };
    let alice: User = serde_json::from_value(serde_json::json!({
        "id": alice_id, "username": "alice", "nickname": "Alice"
    }))?;
    let f1 = make_file(
        "f1",
        "report.pdf",
        (Some("pdf"), Some("application/pdf")),
        (Some(Uuid::from_u128(100)), Some(ch_gen), Some(alice_id)),
    );
    dispatch_files_loaded(
        &mut state,
        req_id,
        0,
        file_results(vec![f1], None, true),
        vec![alice],
    );
    assert!(state.users.contains_key(&alice_id));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if !m.loading && m.file_search.files.len() == 1 && m.active_has_limitation()
    ));

    let alt_tab = |state: &mut AppState, ch| reduce(state, Action::Key(alt(KeyCode::Char(ch))));
    assert!(alt_tab(&mut state, '3').iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchMentions(p)) if p.is_or_search
    )));
    assert!(
        alt_tab(&mut state, '4')
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadFlaggedPosts(_))))
    );
    assert_eq!(alt_tab(&mut state, '2'), Vec::new());
    assert!(alt_tab(&mut state, '1').iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchPosts(p)) if p.terms == "report"
    )));
    Ok(())
}

#[test]
fn file_search_pagination_dedups_and_preserves_selection() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let page0 = seed_files_page0(&mut state, ch_gen, alice_id, "log")?;

    for _ in 0..15 {
        assert_eq!(
            reduce(&mut state, Action::Key(key(KeyCode::Down))),
            Vec::new()
        );
    }
    let fx = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let req1 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] if p.page == 1 => p.request_id,
        other => return Err(format!("expected page 1 SearchFiles, got {other:?}").into()),
    };
    let f_new = make_file(
        "f-20",
        "log-20.txt",
        (Some("txt"), Some("text/plain")),
        (None, Some(ch_gen), Some(alice_id)),
    );
    dispatch_files_loaded(
        &mut state,
        req1,
        1,
        file_results(
            vec![page0[19].clone(), f_new.clone(), f_new],
            Some("f-21"),
            false,
        ),
        Vec::new(),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.file_search.files.len() == 21
                && m.file_search.pagination.page == 1
                && m.selected == 16
                && m.file_search.pagination.has_more
    ));
    Ok(())
}

#[test]
fn file_search_pagination_guards_non_es_duplicates_and_preserves_on_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let page0 = seed_files_page0(&mut state, ch_gen, alice_id, "log")?;

    if let Overlay::Search(m) = &mut state.overlay {
        m.selected = 17;
    }
    let req1 = match reduce(&mut state, Action::Key(key(KeyCode::Down))).as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] if p.page == 1 => p.request_id,
        other => return Err(format!("expected page 1 SearchFiles, got {other:?}").into()),
    };
    dispatch_files_loaded(
        &mut state,
        req1,
        1,
        file_results(page0, Some("f-999"), false),
        Vec::new(),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.file_search.files.len() == 20 && !m.file_search.pagination.has_more
    ));

    if let Overlay::Search(m) = &mut state.overlay {
        m.file_search.pagination.has_more = true;
    }
    let req2 = match reduce(&mut state, Action::Key(key(KeyCode::Down))).as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] => p.request_id,
        other => return Err(format!("expected page 2 SearchFiles, got {other:?}").into()),
    };
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FilesFailed {
            generation,
            request_id: req2,
            message: "files err".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.file_search.files.len() == 20
                && !m.file_search.pagination.loading_more
                && !m.file_search.pagination.has_more
    ));
    assert!(state.banner.as_ref().is_some_and(|b| b.text == "files err"));
    Ok(())
}

fn submit_files_query(
    state: &mut AppState,
    query: &str,
) -> Result<u64, Box<dyn std::error::Error>> {
    let _ = reduce(state, Action::Key(ctrl('f')));
    let _ = reduce(state, Action::Key(alt(KeyCode::Char('2'))));
    for ch in query.chars() {
        let _ = reduce(state, Action::Key(key(KeyCode::Char(ch))));
    }
    match reduce(state, Action::Key(key(KeyCode::Enter))).as_slice() {
        [Effect::Query(QueryEffect::SearchFiles(p))] => Ok(p.request_id),
        other => Err(format!("expected SearchFiles, got {other:?}").into()),
    }
}

#[test]
fn file_filter_cycling_auto_prefetches_and_ctrl_o_ctrl_g_work()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let post_id = Uuid::from_u128(555);
    let req0 = submit_files_query(&mut state, "asset")?;
    let files = vec![
        make_file(
            "pdf-1",
            "spec.pdf",
            (Some("pdf"), Some("application/pdf")),
            (Some(post_id), Some(ch_gen), Some(alice_id)),
        ),
        make_file(
            "img-1",
            "diagram.png",
            (Some("png"), Some("image/png")),
            (None, Some(ch_gen), Some(alice_id)),
        ),
    ];
    dispatch_files_loaded(
        &mut state,
        req0,
        0,
        file_results(files, Some("next-id"), false),
        Vec::new(),
    );

    let fx = reduce(&mut state, Action::Key(alt(KeyCode::Right)));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::SearchFiles(p)) if p.page == 1))
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.file_search.filter == FileTypeFilter::Documents && m.visible_files().len() == 1
    ));

    let fx = reduce(&mut state, Action::Key(ctrl('o')));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::DownloadAttachment(p)) if p.file_id == "pdf-1" && p.open_after
    )));
    let fx = reduce(&mut state, Action::Key(ctrl('g')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPostForJump { post_id: pid, .. }) if *pid == post_id
    )));
    Ok(())
}

#[test]
fn file_enter_opens_media_preview_and_missing_post_shows_notice()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    let _ = reduce(&mut state, Action::Key(alt(KeyCode::Char('2'))));
    if let Overlay::Search(m) = &mut state.overlay {
        m.file_search.submitted_query = "diagram".to_owned();
        m.input.insert_str("diagram");
        m.file_search.files = vec![make_file(
            "img-1",
            "diagram.png",
            (Some("png"), Some("image/png")),
            (None, Some(ch_gen), Some(alice_id)),
        )];
    }
    assert_eq!(reduce(&mut state, Action::Key(ctrl('g'))), Vec::new());
    assert!(state.banner.is_some());
    assert!(matches!(&state.overlay, Overlay::Search(_)));

    let fx = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(&state.overlay, Overlay::MediaPreview(_)));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadPreview { .. })))
    );
    Ok(())
}

#[test]
fn file_enter_on_non_previewable_binary_keeps_modal_open_and_sets_notice()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    let _ = reduce(&mut state, Action::Key(alt(KeyCode::Char('2'))));
    if let Overlay::Search(m) = &mut state.overlay {
        m.file_search.submitted_query = "report".to_owned();
        m.input.insert_str("report");
        m.file_search.files = vec![
            make_file(
                "pdf-1",
                "report.pdf",
                (Some("pdf"), Some("application/pdf")),
                (None, Some(ch_gen), Some(alice_id)),
            ),
            make_file(
                "vid-1",
                "demo.mp4",
                (Some("mp4"), Some("video/mp4")),
                (None, Some(ch_gen), Some(alice_id)),
            ),
        ];
    }

    let fx = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(fx, Vec::new());
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files));
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("report.pdf") && b.text.contains("Ctrl+O"))
    );

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let fx = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(fx, Vec::new());
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files));
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("demo.mp4") && b.text.contains("Ctrl+O"))
    );
    Ok(())
}

#[test]
fn mouse_click_on_search_tabs_filter_chips_and_file_row() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_gen, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(2, 2, 74, 20);
    regions.search_tabs = [
        Rect::new(4, 3, 10, 1),
        Rect::new(15, 3, 7, 1),
        Rect::new(23, 3, 10, 1),
        Rect::new(34, 3, 7, 1),
    ];
    regions.search_file_chips[4] = Rect::new(20, 5, 6, 1);
    regions.overlay_list = Rect::new(4, 7, 68, 10);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    let click = |col, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(click(16, 3)));
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files));

    if let Overlay::Search(m) = &mut state.overlay {
        m.file_search.submitted_query = "main".to_owned();
        m.file_search.files = vec![make_file(
            "code-1",
            "main.rs",
            (Some("rs"), Some("text/x-rust")),
            (None, Some(ch_gen), Some(alice_id)),
        )];
    }
    let _ = reduce(&mut state, Action::Mouse(click(21, 5)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.file_search.filter == FileTypeFilter::Code
    ));

    let fx = reduce(&mut state, Action::Mouse(click(6, 7)));
    assert!(matches!(&state.overlay, Overlay::MediaPreview(_)));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadPreview { .. })))
    );
    Ok(())
}
