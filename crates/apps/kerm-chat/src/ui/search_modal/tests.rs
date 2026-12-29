//! Deterministic `TestBackend` render tests for the Search modal's Files tab.

use kerm_chat_api::models::{
    channel::Channel,
    post::FileInfo,
    server::Server,
    user::{CurrentUser, User},
};
use kerm_chat_core::search::FileTypeFilter;
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend, style::Modifier};
use uuid::Uuid;

use crate::{
    state::{AppState, LoadStatus, Overlay, SearchModalState, SearchTab},
    ui::draw,
};

fn render_frame(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<(ratatui::buffer::Buffer, String), Box<dyn std::error::Error>> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok((buf, out))
}

fn setup_files_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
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
    let alice_id = Uuid::from_u128(11);
    let alice: User = serde_json::from_value(serde_json::json!({
        "id": alice_id,
        "username": "alice",
        "nickname": "Alice Ops"
    }))?;
    let ch_id = Uuid::from_u128(20);
    let channel: Channel = serde_json::from_value(serde_json::json!({
        "id": ch_id,
        "team_id": Uuid::from_u128(2),
        "type": "O",
        "display_name": "Ops Alerts",
        "name": "ops-alerts"
    }))?;
    state.servers = vec![server];
    state.me = Some(me);
    state.users.insert(alice_id, alice);
    state.channels = vec![channel];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_id, alice_id))
}

#[test]
fn files_tab_renders_chips_highlighted_rows_and_loading_more_on_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_files_state()?;

    let mut modal = SearchModalState::open_search("deploy", &state.theme, &state.keymap.common);
    modal.tab = SearchTab::Files;
    modal.configure_input(&state.theme, &state.keymap.common);
    modal.file_search.submitted_query = "deploy".to_owned();
    modal.file_search.pagination.has_more = true;
    modal.file_search.pagination.loading_more = true;
    modal.file_search.files = sample_files(ch_id, alice_id);
    state.overlay = Overlay::Search(Box::new(modal));

    for (w, h) in [(80, 24), (120, 36)] {
        assert_files_tab_frame(&state, w, h)?;
    }
    Ok(())
}

fn sample_files(ch_id: Uuid, alice_id: Uuid) -> Vec<FileInfo> {
    vec![
        FileInfo {
            id: "f1".to_owned(),
            name: "deploy-plan.pdf".to_owned(),
            extension: Some("pdf".to_owned()),
            size: Some(24_576),
            mime_type: Some("application/pdf".to_owned()),
            has_preview_image: false,
            width: None,
            height: None,
            duration: None,
            transcript: None,
            post_id: Some(Uuid::from_u128(99)),
            channel_id: Some(ch_id),
            user_id: Some(alice_id),
            create_at: 1_700_000_000_000,
        },
        FileInfo {
            id: "f2".to_owned(),
            name: "deploy.rs".to_owned(),
            extension: Some("rs".to_owned()),
            size: Some(2048),
            mime_type: Some("text/x-rust".to_owned()),
            has_preview_image: false,
            width: None,
            height: None,
            duration: None,
            transcript: None,
            post_id: None,
            channel_id: Some(ch_id),
            user_id: Some(alice_id),
            create_at: 1_700_000_010_000,
        },
    ]
}

fn assert_files_tab_frame(
    state: &AppState,
    w: u16,
    h: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    let (buf, out) = render_frame(state, w, h)?;
    for needle in [
        "Files",
        "2+",
        "All",
        "Docs",
        "Code",
        "deploy-plan.pdf",
        "[PDF]",
        "24 KB",
        "#Ops Alerts",
        "Alice Ops",
        "Loading more results...",
        "Esc Close",
    ] {
        assert!(
            out.contains(needle),
            "missing {needle:?} on {w}x{h}:\n{out}"
        );
    }
    let has_highlighted_cell = (0..h).any(|y| {
        (0..w).any(|x| {
            let cell = &buf[(x, y)];
            cell.symbol() == "d"
                && cell
                    .modifier
                    .contains(Modifier::BOLD | Modifier::UNDERLINED)
        })
    });
    assert!(
        has_highlighted_cell,
        "expected highlighted 'deploy' filename on {w}x{h}"
    );
    let regions = state.layout.get();
    assert!(regions.search_tabs[1].width > 0);
    assert!(regions.search_file_chips[0].width > 0);
    Ok(())
}

#[test]
fn files_tab_french_chips_window_safely_and_keep_esc_visible_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("fr");
    let (mut state, ..) = setup_files_state()?;

    let mut modal = SearchModalState::open_search("rapport", &state.theme, &state.keymap.common);
    modal.tab = SearchTab::Files;
    modal.configure_input(&state.theme, &state.keymap.common);
    modal.file_search.filter = FileTypeFilter::Video;
    modal.file_search.submitted_query = "rapport".to_owned();
    modal.file_search.files = vec![FileInfo {
        id: "f1".to_owned(),
        name: "rapport.pdf".to_owned(),
        extension: Some("pdf".to_owned()),
        size: Some(1024),
        mime_type: Some("application/pdf".to_owned()),
        has_preview_image: false,
        width: None,
        height: None,
        duration: None,
        transcript: None,
        post_id: None,
        channel_id: None,
        user_id: None,
        create_at: 0,
    }];
    state.overlay = Overlay::Search(Box::new(modal));

    let (_buf, out) = render_frame(&state, 80, 24)?;
    assert!(
        out.contains("Vidéo"),
        "expected active Vidéo chip visible on 80x24:\n{out}"
    );
    assert!(
        out.contains("Esc Fermer"),
        "expected Esc Fermer visible on 80x24:\n{out}"
    );
    assert!(
        out.contains("Aucun fichier ne correspond au filtre"),
        "expected filtered empty state in French:\n{out}"
    );
    let regions = state.layout.get();
    assert!(regions.search_file_chips[7].width > 0);
    Ok(())
}

#[test]
fn files_tab_sparse_filter_prefetch_shows_loading_more_spinner_not_empty_state()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_files_state()?;

    let mut modal = SearchModalState::open_search("deploy", &state.theme, &state.keymap.common);
    modal.tab = SearchTab::Files;
    modal.configure_input(&state.theme, &state.keymap.common);
    modal.file_search.filter = FileTypeFilter::Video;
    modal.file_search.submitted_query = "deploy".to_owned();
    modal.file_search.pagination.has_more = true;
    modal.file_search.pagination.loading_more = true;
    modal.file_search.files = sample_files(ch_id, alice_id);
    assert_eq!(modal.visible_files().len(), 0);
    state.overlay = Overlay::Search(Box::new(modal));

    let (_buf, out) = render_frame(&state, 80, 24)?;
    assert!(
        out.contains("Loading more results..."),
        "expected loading_more spinner while sparse-filter prefetch is in flight:\n{out}"
    );
    assert!(
        !out.contains("No files match"),
        "must not show false empty-state message while loading_more is active:\n{out}"
    );
    Ok(())
}

#[test]
fn operator_completion_strip_renders_on_messages_and_files_tabs_and_hides_when_dismissed()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = setup_files_state()?;

    for tab in [SearchTab::Search, SearchTab::Files] {
        let mut modal = SearchModalState::open_search("from:", &state.theme, &state.keymap.common);
        modal.tab = tab;
        modal.configure_input(&state.theme, &state.keymap.common);
        state.overlay = Overlay::Search(Box::new(modal));

        for (w, h) in [(80, 24), (120, 36)] {
            let (_buf, out) = render_frame(&state, w, h)?;
            assert!(
                out.contains("❯ from:"),
                "input row must remain intact on {tab:?} {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("  Tab @alice"),
                "expected operator completion strip on {tab:?} {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("Tab Complete"),
                "expected updated footer Tab hint on {tab:?} {w}x{h}:\n{out}"
            );
            if tab == SearchTab::Files {
                assert!(
                    out.contains("All") && out.contains("Docs"),
                    "expected file chips alongside completion strip on {w}x{h}:\n{out}"
                );
            }
        }

        if let Overlay::Search(modal) = &mut state.overlay {
            modal.operator_dismissed = true;
        }
        let (_buf, out) = render_frame(&state, 80, 24)?;
        assert!(
            !out.contains("  Tab @alice"),
            "dismissed completion strip must not render on {tab:?}:\n{out}"
        );
        assert!(
            !out.contains("Tab Complete"),
            "footer must clear Tab Complete after dismissal on {tab:?}:\n{out}"
        );
        if tab == SearchTab::Search {
            assert!(
                out.contains("Tab Switch"),
                "footer must revert to Tab Switch after dismissal on {tab:?}:\n{out}"
            );
        }
    }
    Ok(())
}

#[test]
fn mentions_tab_renders_all_four_tabs_highlighted_terms_and_loading_more_en_and_fr()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_files_state()?;
    let p1 = crate::test_helpers::test_post(
        Uuid::from_u128(301),
        ch_id,
        alice_id,
        "Hey @me please check the deploy status",
    );
    let p2 = crate::test_helpers::test_post(
        Uuid::from_u128(302),
        ch_id,
        alice_id,
        "Following up with @me on Ops Alerts",
    );

    for (locale, expected_tabs, esc_label) in [
        (
            "en",
            ["Messages", "Files", "Mentions", "Saved"],
            "Esc Close",
        ),
        (
            "fr",
            ["Messages", "Fichiers", "Mentions", "Sauvés"],
            "Esc Fermer",
        ),
    ] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let mut modal = SearchModalState::open_mentions(&state.theme, &state.keymap.common);
        modal.mentions.query = "@me me".to_owned();
        modal.mentions.loaded = true;
        modal.mentions.posts = vec![p1.clone(), p2.clone()];
        modal.mentions.matches.insert(p1.id, vec!["@me".to_owned()]);
        modal.mentions.pagination.has_more = true;
        modal.mentions.pagination.loading_more = true;
        state.overlay = Overlay::Search(Box::new(modal));

        for (w, h) in [(80, 24), (120, 36)] {
            assert_mentions_tab_frame(&state, (locale, w, h), expected_tabs, esc_label)?;
        }
    }
    Ok(())
}

fn assert_mentions_tab_frame(
    state: &AppState,
    (locale, w, h): (&str, u16, u16),
    expected_tabs: [&str; 4],
    esc_label: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let (buf, out) = render_frame(state, w, h)?;
    for tab_label in expected_tabs {
        assert!(
            out.contains(tab_label),
            "missing tab {tab_label:?} ({locale}, {w}x{h}):\n{out}"
        );
    }
    let loading_more_text = rust_i18n::t!("search.loading_more");
    for needle in ["2+", esc_label, loading_more_text.as_ref()] {
        assert!(
            out.contains(needle),
            "missing {needle:?} ({locale}, {w}x{h}):\n{out}"
        );
    }
    let regions = state.layout.get();
    let tab_y = regions.search_tabs[0].y;
    for (idx, rect) in regions.search_tabs.iter().enumerate() {
        assert!(
            rect.width > 0 && rect.y == tab_y,
            "tab {idx} clipped ({locale}, {w}x{h}): {rect:?}"
        );
    }
    let has_highlighted_at = (0..h).any(|y| {
        (0..w).any(|x| {
            let cell = &buf[(x, y)];
            cell.symbol() == "@"
                && cell
                    .modifier
                    .contains(Modifier::BOLD | Modifier::UNDERLINED)
        })
    });
    assert!(
        has_highlighted_at,
        "expected highlighted '@me' snippet ({locale}, {w}x{h}):\n{out}"
    );
    Ok(())
}
