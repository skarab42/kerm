//! Reducer and mouse interaction tests for the multi-item post picker (`o`, `s`, `g`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{channel::Channel, post::Post, server::Server};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, MediaEffect, reduce};
use crate::state::{AppState, FocusPane, LoadStatus, Overlay, PostItemAction};

fn seed_state_with_post(post: Post) -> Result<AppState, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let server: Server = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(2)
    }))?;
    let channel: Channel = serde_json::from_value(json!({
        "id": post.channel_id,
        "team_id": Uuid::from_u128(2),
        "type": "O",
        "display_name": "general",
        "name": "general"
    }))?;
    state.servers = vec![server];
    state.channels = vec![channel];
    state.active_channel_id = Some(post.channel_id);
    state.stream.selected_post_id = Some(post.id);
    state.stream.posts = vec![post];
    state.stream.posts_revision = 1;
    state.focus = FocusPane::Messages;
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok(state)
}

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn post_with_files_and_message(
    id: u128,
    channel_id: Uuid,
    message: &str,
    files: &serde_json::Value,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": message,
        "create_at": 1_765_026_100_000_u64,
        "metadata": { "files": files }
    }))
}

#[test]
fn open_single_file_fast_path_and_multi_item_picker() -> Result<(), Box<dyn std::error::Error>> {
    let ch = Uuid::from_u128(10);
    let single = post_with_files_and_message(
        100,
        ch,
        "single file",
        &json!([{ "id": "f1", "name": "report.pdf", "size": 2048 }]),
    )?;
    let mut state = seed_state_with_post(single)?;

    let fx = reduce(&mut state, key(KeyCode::Char('o')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))]
            if p.file_id == "f1" && p.filename == "report.pdf" && p.open_after
    ));

    let multi = post_with_files_and_message(
        101,
        ch,
        "see https://example.com/docs and https://example.org/changelog",
        &json!([{ "id": "f2", "name": "spec.md", "size": 512 }]),
    )?;
    let mut state = seed_state_with_post(multi)?;

    let fx_open = reduce(&mut state, key(KeyCode::Char('o')));
    assert_eq!(fx_open.len(), 0);
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p)
            if p.action == PostItemAction::Open && p.items.len() == 3 && p.selected == 0
    ));

    // Navigate to item 1 (first link) and confirm -> opens URL.
    let _ = reduce(&mut state, key(KeyCode::Down));
    let fx_link = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx_link.as_slice(),
        [Effect::Media(MediaEffect::OpenUrl(url))] if url == "https://example.com/docs"
    ));

    // Re-open picker and confirm item 0 -> downloads file with open_after = true.
    let _ = reduce(&mut state, key(KeyCode::Char('o')));
    let fx_file = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx_file.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))]
            if p.file_id == "f2" && p.filename == "spec.md" && p.open_after
    ));
    Ok(())
}

#[test]
fn save_single_file_fast_path_and_multi_file_picker() -> Result<(), Box<dyn std::error::Error>> {
    let ch = Uuid::from_u128(10);
    let single = post_with_files_and_message(
        110,
        ch,
        "one file",
        &json!([{ "id": "f1", "name": "photo.png", "size": 4096 }]),
    )?;
    let mut state = seed_state_with_post(single)?;

    let fx = reduce(&mut state, key(KeyCode::Char('s')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))]
            if p.file_id == "f1" && p.filename == "photo.png" && !p.open_after
    ));

    let multi = post_with_files_and_message(
        111,
        ch,
        "two files",
        &json!([
            { "id": "f1", "name": "first.png", "size": 100 },
            { "id": "f2", "name": "second.pdf", "size": 200 }
        ]),
    )?;
    let mut state = seed_state_with_post(multi)?;

    let fx_open = reduce(&mut state, key(KeyCode::Char('s')));
    assert_eq!(fx_open.len(), 0);
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p)
            if p.action == PostItemAction::Save && p.items.len() == 2 && p.selected == 0
    ));

    let _ = reduce(&mut state, key(KeyCode::Down));
    let fx_save = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx_save.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))]
            if p.file_id == "f2" && p.filename == "second.pdf" && !p.open_after
    ));
    Ok(())
}

fn permalink_embed_json(target_id: Uuid, channel_id: Uuid, msg: &str) -> serde_json::Value {
    json!({
        "type": "permalink",
        "data": {
            "post_id": target_id,
            "channel_id": channel_id,
            "channel_display_name": "general",
            "channel_type": "O",
            "post": {
                "id": target_id,
                "channel_id": channel_id,
                "user_id": Uuid::from_u128(99),
                "message": msg,
                "create_at": 1_765_026_000_000_u64
            }
        }
    })
}

#[test]
fn jump_single_permalink_fast_path_and_multi_permalink_picker()
-> Result<(), Box<dyn std::error::Error>> {
    let ch = Uuid::from_u128(10);
    let target_a = Uuid::from_u128(201);
    let target_b = Uuid::from_u128(202);
    let post_a: Post = serde_json::from_value(json!({
        "id": target_a, "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": "Target A", "create_at": 1_765_026_000_000_u64
    }))?;
    let post_b: Post = serde_json::from_value(json!({
        "id": target_b, "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": "Target B", "create_at": 1_765_026_010_000_u64
    }))?;

    let single_quote: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(210), "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": "quote one", "create_at": 1_765_026_100_000_u64,
        "metadata": { "embeds": [permalink_embed_json(target_a, ch, "Target A")] }
    }))?;
    let mut state = seed_state_with_post(single_quote)?;
    state.stream.posts.insert(0, post_a.clone());
    let _ = reduce(&mut state, key(KeyCode::Char('g')));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.stream.selected_post_id, Some(target_a));

    let multi_quote: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(211), "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": "quote two", "create_at": 1_765_026_200_000_u64,
        "metadata": {
            "embeds": [
                permalink_embed_json(target_a, ch, "Target A"),
                permalink_embed_json(target_b, ch, "Target B")
            ]
        }
    }))?;
    let mut state = seed_state_with_post(multi_quote)?;
    state.stream.posts.insert(0, post_a);
    state.stream.posts.insert(1, post_b);

    let _ = reduce(&mut state, key(KeyCode::Char('g')));
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p)
            if p.action == PostItemAction::JumpPermalink && p.items.len() == 2 && p.selected == 0
    ));

    let _ = reduce(&mut state, key(KeyCode::Down));
    let _ = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.stream.selected_post_id, Some(target_b));
    Ok(())
}

#[test]
fn mouse_wheel_and_click_activate_picker_row() -> Result<(), Box<dyn std::error::Error>> {
    let ch = Uuid::from_u128(10);
    let post = post_with_files_and_message(
        120,
        ch,
        "links https://one.example.com and https://two.example.com",
        &json!([{ "id": "f1", "name": "notes.txt", "size": 64 }]),
    )?;
    let mut state = seed_state_with_post(post)?;

    let _ = reduce(&mut state, key(KeyCode::Char('o')));
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;

    let list_area = state.layout.get().overlay_list;
    assert!(list_area.height >= 3, "expected picker list area >= 3 rows");

    let _ = reduce(
        &mut state,
        mouse(MouseEventKind::ScrollDown, list_area.x + 1, list_area.y),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p) if p.selected == 1
    ));

    let fx = reduce(
        &mut state,
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            list_area.x + 2,
            list_area.y + 2,
        ),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::OpenUrl(url))] if url == "https://two.example.com"
    ));
    Ok(())
}
