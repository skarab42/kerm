//! Ratatui rendering tests for the dedicated Threads view and pinned sidebar entry.

use kerm_chat_api::models::{
    channel::Channel,
    server::Server,
    thread::ThreadSummary,
    user::{CurrentUser, User},
};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use super::draw;
use crate::state::{AppState, FocusPane, LoadStatus, MainView, ThreadsFilter};

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, Box<dyn std::error::Error>> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok(out)
}

fn seeded_threads_ui_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    let team_id = Uuid::from_u128(10);
    let ch_id = Uuid::from_u128(11);
    let user_id = Uuid::from_u128(12);
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": team_id
    }))?;
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(13), "user_id": 42, "username": "me"
    }))?;
    let alice: User = serde_json::from_value(serde_json::json!({
        "id": user_id, "username": "alice", "first_name": "Alice", "last_name": "Liddell"
    }))?;
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": ch_id, "team_id": team_id, "type": "O", "display_name": "Engineering", "name": "engineering"
    }))?;
    let summary: ThreadSummary = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(20),
        "reply_count": 4,
        "last_reply_at": 1_700_000_050_000_u64,
        "last_viewed_at": 1_700_000_000_000_u64,
        "unread_replies": 2,
        "unread_mentions": 1,
        "post": {
            "id": Uuid::from_u128(20),
            "channel_id": ch_id,
            "user_id": user_id,
            "message": "Deploy checklist for v0.2",
            "create_at": 1_700_000_000_000_u64
        }
    }))?;

    state.servers = vec![server];
    state.me = Some(me);
    state.channels = vec![ch];
    state.users.insert(user_id, alice);
    state.threads_view.inbox.unread_threads_count = 3;
    state.threads_view.inbox.unread_threads_mentions = 1;
    state.main_view = MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    state.threads_view.inbox.threads = vec![summary];
    state.rebuild_sidebar();
    state.select_threads_view_row();
    Ok(state)
}

#[test]
fn wide_threads_view_renders_sidebar_badge_split_rows_and_empty_detail_prompt()
-> Result<(), Box<dyn std::error::Error>> {
    let state = seeded_threads_ui_state()?;
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let out = render_to_string(&state, 120, 28)?;
    assert!(out.contains("↳ Threads"));
    assert!(out.contains("@1"));
    assert!(out.contains("Unread (3)"));
    assert!(out.contains("alice"));
    assert!(out.contains("#Engineering"));
    assert!(out.contains("Deploy checklist for v0.2"));
    assert!(out.contains("Select a thread to view replies"));
    assert!(out.contains("All/Unread"));
    assert!(out.contains("Unfollow"));
    Ok(())
}

#[test]
fn narrow_threads_view_and_empty_states_render_cleanly_in_en_and_fr()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = seeded_threads_ui_state()?;
    state.threads_view.inbox.threads.clear();
    state.threads_view.inbox.filter = ThreadsFilter::Unread;
    state.threads_view.inbox.unread_threads_count = 0;
    state.threads_view.inbox.unread_threads_mentions = 0;

    for (locale, expected) in [
        ("en", "All caught up — no unread threads."),
        ("fr", "Tu es à jour — aucun thread non lu."),
    ] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let out = render_to_string(&state, 80, 24)?;
        assert!(out.contains(expected), "missing empty state in {locale}");
    }
    Ok(())
}

#[test]
fn threads_view_loading_state_shows_single_spinner_without_header_duplicate()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = seeded_threads_ui_state()?;
    state.threads_view.inbox.threads.clear();
    state.threads_view.inbox.load_phase = crate::state::ThreadsLoadPhase::Loading;
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let out = render_to_string(&state, 120, 28)?;
    let spinner = crate::ui::spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
    let count = out.matches(spinner).count();
    assert_eq!(
        count, 1,
        "expected a single spinner in loading body, found {count} in:\n{out}"
    );
    Ok(())
}

#[test]
fn odd_height_threads_list_trailing_blank_row_click_is_noop()
-> Result<(), Box<dyn std::error::Error>> {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    let mut state = seeded_threads_ui_state()?;
    let ch_id = state.channels[0].id;
    let user_id = *state.users.keys().next().ok_or("expected seeded user_id")?;
    state.threads_view.inbox.threads = (0..10_u128)
        .map(|i| {
            let id = Uuid::from_u128(100 + i);
            serde_json::from_value(serde_json::json!({
                "id": id,
                "reply_count": 2,
                "last_reply_at": 1_700_000_050_000_u64 + u64::try_from(i).unwrap_or(0),
                "last_viewed_at": 1_700_000_000_000_u64,
                "unread_replies": 0,
                "unread_mentions": 0,
                "post": {
                    "id": id,
                    "channel_id": ch_id,
                    "user_id": user_id,
                    "message": format!("Thread {i}"),
                    "create_at": 1_700_000_000_000_u64
                }
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    state.threads_view.selected_index = 0;

    let _ = render_to_string(&state, 80, 24)?;
    let list = state.layout.get().threads_list;
    assert_eq!(
        list.height, 16,
        "8 rendered 2-row items in the 17-row odd body at 80x24 should occupy 16 rows"
    );

    let fx = crate::action::reduce(
        &mut state,
        crate::action::Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: list.x + 1,
            row: list.y + list.height,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(fx.len(), 0);
    assert_eq!(state.threads_view.selected_index, 0);
    assert!(state.thread.is_none());
    Ok(())
}
