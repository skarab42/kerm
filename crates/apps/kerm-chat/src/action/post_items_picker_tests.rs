//! Reducer and mouse interaction tests for the multi-item post picker (`o`, `s`, `g`).

use kerm_chat_api::{
    PostPageCursor,
    models::{channel::Channel, post::Post, server::Server},
};
use kerm_chat_core::attachments::PermalinkTarget;
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, MediaEffect, PostAction, QueryEffect, reduce};
use crate::state::{
    AppState, BannerKind, FocusPane, LoadStatus, Overlay, PostItemAction, PostPickerItem,
};

fn seed_state_with_post(post: Post) -> Result<AppState, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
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
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 1;
    state.focus = FocusPane::Messages;
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok(state)
}

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: Modifiers::NONE,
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
    state.stream.buffer.posts.insert(0, post_a.clone());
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
    state.stream.buffer.posts.insert(0, post_a);
    state.stream.buffer.posts.insert(1, post_b);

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

const LOCAL_PERMALINK_ID: Uuid = Uuid::from_u128(301);
const REMOTE_PERMALINK_ID: Uuid = Uuid::from_u128(302);
const EMBEDDED_PERMALINK_ID: Uuid = Uuid::from_u128(303);

fn seed_multi_permalink_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let ch = Uuid::from_u128(10);
    let local_post: Post = serde_json::from_value(json!({
        "id": LOCAL_PERMALINK_ID, "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": "Cached locally", "create_at": 1_765_026_000_000_u64
    }))?;
    let msg = format!(
        "See https://acme.kchat.infomaniak.com/acme/pl/{LOCAL_PERMALINK_ID} \
         and https://acme.kchat.infomaniak.com/acme/pl/{REMOTE_PERMALINK_ID} \
         and https://acme.kchat.infomaniak.com/acme/pl/{EMBEDDED_PERMALINK_ID}"
    );
    let host_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(310), "channel_id": ch, "user_id": Uuid::from_u128(99),
        "message": msg, "create_at": 1_765_026_100_000_u64,
        "metadata": { "embeds": [permalink_embed_json(EMBEDDED_PERMALINK_ID, ch, "Server embedded")] }
    }))?;
    let mut state = seed_state_with_post(host_post)?;
    state.stream.buffer.posts.insert(0, local_post);
    Ok(state)
}

#[test]
fn jump_multi_permalink_urls_with_single_server_embed_uses_local_cache_and_remote_fetch()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = seed_multi_permalink_state()?;

    let fx = reduce(&mut state, key(KeyCode::Char('g')));
    assert_eq!(fx.len(), 0);
    let Overlay::PostItemsPicker(picker) = &state.overlay else {
        return Err("expected PostItemsPicker overlay".into());
    };
    assert_eq!(picker.action, PostItemAction::JumpPermalink);
    assert_eq!(picker.items.len(), 3);
    assert!(matches!(
        &picker.items[0],
        PostPickerItem::Permalink(PermalinkTarget::Embed(e))
            if e.post_id == LOCAL_PERMALINK_ID && e.post.message == "Cached locally"
    ));
    assert!(matches!(
        &picker.items[1],
        PostPickerItem::Permalink(PermalinkTarget::PostId { post_id, .. })
            if *post_id == REMOTE_PERMALINK_ID
    ));
    assert!(matches!(
        &picker.items[2],
        PostPickerItem::Permalink(PermalinkTarget::Embed(e)) if e.post_id == EMBEDDED_PERMALINK_ID
    ));

    let fx_local = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(fx_local.len(), 0);
    assert_eq!(state.stream.selected_post_id, Some(LOCAL_PERMALINK_ID));

    state.stream.selected_post_id = Some(Uuid::from_u128(310));
    let _ = reduce(&mut state, key(KeyCode::Char('g')));
    let _ = reduce(&mut state, key(KeyCode::Down));
    let fx_remote = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx_remote.as_slice(),
        [Effect::Query(QueryEffect::LoadPostForJump { generation, subdomain, post_id })]
            if *generation == state.workspace_generation
                && subdomain.as_str() == "acme"
                && *post_id == REMOTE_PERMALINK_ID
    ));
    Ok(())
}

fn dispatch_jump_loaded(state: &mut AppState, generation: u64, post: Post) -> Vec<Effect> {
    reduce(
        state,
        Action::Post(PostAction::ForJumpLoaded {
            generation,
            result: Ok(Box::new(post)),
        }),
    )
}

#[test]
fn post_for_jump_loaded_handles_stale_deleted_unavailable_and_valid_targets()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch, other_ch) = (Uuid::from_u128(10), Uuid::from_u128(11));
    let mut state = seed_multi_permalink_state()?;
    state.channels.push(serde_json::from_value(json!({
        "id": other_ch, "team_id": Uuid::from_u128(2),
        "type": "O", "display_name": "releases", "name": "releases"
    }))?);

    let current_gen = state.workspace_generation;
    let remote_post: Post = serde_json::from_value(json!({
        "id": REMOTE_PERMALINK_ID, "channel_id": other_ch, "user_id": Uuid::from_u128(99),
        "message": "Remote post", "create_at": 1_765_026_050_000_u64
    }))?;
    assert_eq!(
        dispatch_jump_loaded(&mut state, current_gen + 99, remote_post.clone()).len(),
        0
    );
    assert_eq!(state.active_channel_id, Some(ch));

    let mut deleted_post = remote_post.clone();
    deleted_post.delete_at = Some(1_765_026_090_000);
    assert_eq!(
        dispatch_jump_loaded(&mut state, current_gen, deleted_post).len(),
        0
    );
    assert!(state.banner.is_some());

    let mut foreign_post = remote_post.clone();
    foreign_post.channel_id = Uuid::from_u128(999);
    assert_eq!(
        dispatch_jump_loaded(&mut state, current_gen, foreign_post).len(),
        0
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error)
    );

    let loaded_fx = dispatch_jump_loaded(&mut state, current_gen, remote_post);
    assert_eq!(state.active_channel_id, Some(other_ch));
    assert_eq!(state.pending_jump_post_id, Some(REMOTE_PERMALINK_ID));
    assert!(loaded_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == other_ch && p.cursor == PostPageCursor::Around(REMOTE_PERMALINK_ID)
    )));
    Ok(())
}

#[test]
fn cached_dm_permalink_resolves_peer_username_instead_of_raw_slug()
-> Result<(), Box<dyn std::error::Error>> {
    let (me_id, peer_id, dm_ch_id) = (
        Uuid::from_u128(50),
        Uuid::from_u128(51),
        Uuid::from_u128(52),
    );
    let (dm_post_id, second_id) = (Uuid::from_u128(401), Uuid::from_u128(402));
    let dm_post: Post = serde_json::from_value(json!({
        "id": dm_post_id, "channel_id": dm_ch_id, "user_id": peer_id,
        "message": "DM secret note", "create_at": 1_765_026_000_000_u64
    }))?;
    let host_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(410), "channel_id": dm_ch_id, "user_id": me_id,
        "message": format!(
            "See https://acme.kchat.infomaniak.com/acme/pl/{dm_post_id} \
             and https://acme.kchat.infomaniak.com/acme/pl/{second_id}"
        ),
        "create_at": 1_765_026_100_000_u64
    }))?;

    let mut state = seed_state_with_post(host_post)?;
    state.me = Some(serde_json::from_value(json!({
        "id": me_id, "user_id": 50, "username": "me"
    }))?);
    state.users.insert(
        peer_id,
        serde_json::from_value(json!({ "id": peer_id, "user_id": 51, "username": "alice" }))?,
    );
    state.channels = vec![serde_json::from_value(json!({
        "id": dm_ch_id, "team_id": "", "type": "D",
        "display_name": "", "name": format!("{me_id}__{peer_id}")
    }))?];
    state.stream.buffer.posts.insert(0, dm_post);
    state.rebuild_sidebar();

    let fx = reduce(&mut state, key(KeyCode::Char('g')));
    assert_eq!(fx.len(), 0);
    let Overlay::PostItemsPicker(picker) = &state.overlay else {
        return Err("expected PostItemsPicker overlay".into());
    };
    assert!(matches!(
        &picker.items[0],
        PostPickerItem::Permalink(PermalinkTarget::Embed(e))
            if e.post_id == dm_post_id
                && e.channel_display_name.as_deref() == Some("alice")
                && e.channel_type.as_deref() == Some("D")
    ));
    Ok(())
}

#[test]
fn copy_code_handles_zero_single_preview_and_ephemeral() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let ch = Uuid::from_u128(10);

    // 0 code blocks -> info notice, no effect.
    let plain = post_with_files_and_message(500, ch, "no fenced blocks `inline`", &json!([]))?;
    let mut state = seed_state_with_post(plain)?;
    let fx = reduce(&mut state, key(KeyCode::Char('Y')));
    assert_eq!(fx.len(), 0);
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Info && b.text.contains("no fenced code"))
    );

    // 1 code block -> direct CopyToClipboard (allowed in Public Channel Preview Mode).
    let single = post_with_files_and_message(
        501,
        ch,
        "Run:\n```rust,no_run\nfn main() {}\n```",
        &json!([]),
    )?;
    let mut state = seed_state_with_post(single)?;
    state.preview_channel = state.channels.first().cloned();
    let fx = reduce(&mut state, key(KeyCode::Char('Y')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::CodeBlock,
        })] if text == "fn main() {}"
    ));

    // Ephemeral post with single code block -> also copies directly.
    let ephemeral: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(502),
        "channel_id": ch,
        "user_id": Uuid::from_u128(99),
        "type": "system_ephemeral",
        "message": "```\necho ok\n```",
        "create_at": 1_765_026_100_000_u64,
    }))?;
    let mut state = seed_state_with_post(ephemeral)?;
    let fx = reduce(&mut state, key(KeyCode::Char('Y')));
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::CodeBlock,
        })] if text == "echo ok"
    ));
    Ok(())
}

#[test]
fn copy_code_opens_multi_block_picker_and_works_in_thread_pane()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let ch = Uuid::from_u128(10);
    let multi = post_with_files_and_message(
        503,
        ch,
        "```rust\nlet a = 1;\n```\n\n~~~sh\necho hi\necho bye\n~~~",
        &json!([]),
    )?;
    let mut state = seed_state_with_post(multi)?;
    let fx = reduce(&mut state, key(KeyCode::Char('Y')));
    assert_eq!(fx.len(), 0);
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p)
            if p.action == PostItemAction::CopyCode && p.items.len() == 2 && p.selected == 0
    ));
    let _ = reduce(&mut state, key(KeyCode::Down));
    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::CodeBlock,
        })] if text == "echo hi\necho bye"
    ));

    let single = post_with_files_and_message(505, ch, "```rust\nfn main() {}\n```", &json!([]))?;
    let mut state = seed_state_with_post(single.clone())?;
    let _ = state.open_thread(ch, single.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(single.id);
    }
    state.focus = FocusPane::ThreadMessages;
    let fx = reduce(&mut state, key(KeyCode::Char('Y')));
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::CodeBlock,
        })] if text == "fn main() {}"
    ));
    Ok(())
}

#[test]
fn copy_code_picker_renders_cleanly_at_80x24_and_no_color() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let ch = Uuid::from_u128(10);
    let multi = post_with_files_and_message(
        504,
        ch,
        "```rust\nlet x = 1;\n```\n\n```\nline1\nline2\n```",
        &json!([]),
    )?;
    let mut state = seed_state_with_post(multi)?;
    let _ = reduce(&mut state, key(KeyCode::Char('Y')));

    for theme in [
        kerm_tui::Theme::from_preset(ThemePreset::Kerm),
        kerm_tui::Theme::monochrome(),
    ] {
        state.theme = theme;
        let out = crate::test_helpers::render_app_to_string(&state, 80, 24)?;
        assert!(out.contains("Copy code block (2)"), "got:\n{out}");
        assert!(out.contains("#1 rust · let x = 1;"), "got:\n{out}");
        assert!(out.contains("1 line"), "got:\n{out}");
        assert!(out.contains("#2 · line1"), "got:\n{out}");
        assert!(out.contains("2 lines"), "got:\n{out}");
    }
    Ok(())
}
