//! Tests for wide Markdown tables, wide fenced code blocks, inline horizontal scrollbars,
//! keyboard/mouse horizontal scrolling, and wide `MediaPreview` horizontal scrolling.

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::{
    action::{Action, reduce},
    state::{AppState, FocusPane, LoadStatus, MediaPreviewContent, MediaPreviewState, Overlay},
};

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, Box<dyn std::error::Error>> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| super::draw(frame, state))?;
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

fn make_post(id: u128, channel_id: Uuid, message: &str) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(100),
        "message": message,
        "create_at": 1_765_026_000_000_u64,
    }))
}

fn setup_channel_state(message: &str) -> Result<(AppState, Uuid), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": ch_id,
        "team_id": Uuid::from_u128(2),
        "type": "O",
        "display_name": "General",
        "name": "general",
    }))?;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.rebuild_sidebar();
    let post = make_post(10, ch_id, message)?;
    let post_id = post.id;
    state.stream.buffer.posts = vec![post];
    state.stream.selected_post_id = Some(post_id);
    state.stream.bump_revision();
    state.focus = FocusPane::Messages;
    Ok((state, post_id))
}

const FITTING_TABLE_MD: &str = "\
| Service | Description |
| --- | --- |
| kChat | Real-time team messaging with channels and threads |
";

const WIDE_TABLE_MD: &str = "\
| C01 | C02 | C03 | C04 | C05 | C06 | C07 | C08 | C09 | C10 | C11 | C12 | C13 | C14 | C15 | C16 | C17 | C18 | C19 | C20 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| v01 | v02 | v03 | v04 | v05 | v06 | v07 | v08 | v09 | v10 | v11 | v12 | v13 | v14 | v15 | v16 | v17 | v18 | v19 | Z99 |
";

const WIDE_CODE_MD: &str = "\
```rust
let long_line = \"START_CODE_0123456789_0123456789_0123456789_0123456789_0123456789_TAIL_CODE\";
```
";

#[test]
fn fitting_gfm_table_wraps_cells_without_inline_scrollbar_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let (state, post_id) = setup_channel_state(FITTING_TABLE_MD)?;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_to_string(&state, w, h)?;
        assert!(
            out.contains("Service"),
            "expected header at {w}x{h}:\n{out}"
        );
        assert!(out.contains("kChat"), "expected cell at {w}x{h}:\n{out}");
        assert!(
            !out.contains('◂') && !out.contains('▸'),
            "fitting table should not render inline scrollbar at {w}x{h}:\n{out}"
        );
        assert!(
            !state.stream.post_has_horizontal_overflow(post_id),
            "fitting table should report zero overflow at {w}x{h}"
        );
    }
    Ok(())
}

fn send_key(state: &mut AppState, code: KeyCode, modifiers: Modifiers) {
    let _ = reduce(state, Action::Key(KeyEvent::new(code, modifiers)));
}

fn send_mouse(state: &mut AppState, kind: MouseEventKind, pos: (u16, u16), modifiers: Modifiers) {
    let _ = reduce(
        state,
        Action::Mouse(MouseEvent {
            kind,
            column: pos.0,
            row: pos.1,
            modifiers,
        }),
    );
}

#[test]
fn wide_table_and_code_block_preserve_gutter_and_scroll_via_keyboard_in_channel_and_thread()
-> Result<(), Box<dyn std::error::Error>> {
    let combined = format!("{WIDE_TABLE_MD}\n{WIDE_CODE_MD}");
    let (mut state, post_id) = setup_channel_state(&combined)?;

    let before = render_to_string(&state, 80, 24)?;
    assert!(before.contains('◂') && before.contains('▸'));
    assert!(before.contains("START_CODE") && !before.contains("Z99"));
    assert!(state.stream.post_has_horizontal_overflow(post_id));

    for _ in 0..16 {
        send_key(&mut state, KeyCode::Right, Modifiers::SHIFT);
    }
    assert!(state.stream.post_scroll_x(post_id) > 0);
    let scrolled = render_to_string(&state, 80, 24)?;
    assert!(scrolled.contains("Z99") && scrolled.contains("TAIL_CODE"));
    assert!(scrolled.lines().filter(|l| l.contains("  ┃ ")).count() >= 4);

    for _ in 0..16 {
        send_key(&mut state, KeyCode::Left, Modifiers::SHIFT);
    }
    assert_eq!(state.stream.post_scroll_x(post_id), 0);

    // Vim preset additionally supports `H`/`L` horizontal scrolling.
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    let root = state.stream.buffer.posts[0].clone();
    let _ = state.open_thread(root.channel_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(post_id);
        thread.stream.bump_revision();
    }
    state.focus = FocusPane::ThreadMessages;
    let _ = render_to_string(&state, 120, 36)?;
    send_key(&mut state, KeyCode::Char('L'), Modifiers::NONE);
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.stream.post_scroll_x(post_id) > 0)
    );
    Ok(())
}

#[test]
fn mouse_horizontal_wheel_shift_wheel_and_scrollbar_click_pan_wide_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, post_id) = setup_channel_state(WIDE_TABLE_MD)?;
    let _ = render_to_string(&state, 80, 24)?;

    let regions = state.layout.get();
    let hit = state
        .stream
        .render_cache
        .borrow()
        .scrollbar_hits
        .first()
        .copied()
        .ok_or("expected an inline scrollbar hit target")?;
    let bar_y = regions
        .messages_stream
        .y
        .saturating_add(hit.visual_line.saturating_sub(regions.stream_top_line));
    let left_x = regions.messages_stream.x.saturating_add(hit.start_col);
    let right_x = left_x.saturating_add(hit.width.saturating_sub(1));
    let mid_x = left_x.saturating_add(hit.width / 2);

    let none = Modifiers::NONE;
    let click = MouseEventKind::Down(MouseButton::Left);
    send_mouse(&mut state, click, (right_x, bar_y), none);
    assert_eq!(state.stream.post_scroll_x(post_id), 6);

    send_mouse(&mut state, click, (left_x, bar_y), none);
    assert_eq!(state.stream.post_scroll_x(post_id), 0);

    send_mouse(&mut state, click, (mid_x, bar_y), none);
    let mid_scroll = state.stream.post_scroll_x(post_id);
    assert!(mid_scroll > 0 && mid_scroll < hit.max_scroll_x);

    let above = (mid_x, bar_y.saturating_sub(1));
    send_mouse(&mut state, MouseEventKind::ScrollRight, above, none);
    let after_right = state.stream.post_scroll_x(post_id);
    assert!(after_right > mid_scroll);

    send_mouse(
        &mut state,
        MouseEventKind::ScrollUp,
        above,
        Modifiers::SHIFT,
    );
    assert!(state.stream.post_scroll_x(post_id) < after_right);
    Ok(())
}

#[test]
fn media_preview_wide_markdown_scrolls_horizontally_and_renders_bottom_scrollbar()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.open_overlay(Overlay::MediaPreview(Box::new(MediaPreviewState {
        request_id: 1,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "report.md".to_owned(),
        subtitle: "256 B".to_owned(),
        content: MediaPreviewContent::Text {
            raw: WIDE_TABLE_MD.to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: true,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    })));

    let before = render_to_string(&state, 80, 24)?;
    assert!(state.layout.get().overlay_max_scroll_x > 0);
    assert!(before.contains("←/→") && !before.contains("Z99"));

    for _ in 0..16 {
        send_key(&mut state, KeyCode::Right, Modifiers::NONE);
    }
    let after = render_to_string(&state, 80, 24)?;
    assert!(after.contains("Z99"));

    let modal = state.layout.get().overlay_modal;
    send_mouse(
        &mut state,
        MouseEventKind::ScrollUp,
        (modal.x + 2, modal.y + 2),
        Modifiers::SHIFT,
    );
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Err("expected MediaPreview overlay".into());
    };
    let MediaPreviewContent::Text { scroll_x, .. } = preview.content else {
        return Err("expected Text preview content".into());
    };
    assert!(scroll_x < state.layout.get().overlay_max_scroll_x);
    Ok(())
}

#[test]
fn webhook_attachment_wide_code_block_scrolls_horizontally_and_highlights_when_selected()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, post_id) = setup_channel_state("")?;
    let ch_id = state.active_channel_id.ok_or("missing active channel")?;
    let webhook_post: Post = serde_json::from_value(serde_json::json!({
        "id": post_id,
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(100),
        "message": "",
        "create_at": 1_765_026_000_000_u64,
        "props": {
            "from_webhook": "true",
            "attachments": [{ "title": "Build log", "text": WIDE_CODE_MD }]
        }
    }))?;
    state.stream.buffer.posts = vec![webhook_post];
    state.stream.bump_revision();

    let before = render_to_string(&state, 80, 24)?;
    assert!(before.contains("START_CODE") && !before.contains("TAIL_CODE"));
    assert!(before.contains('◂') && before.contains('▸'));
    assert!(state.stream.post_has_horizontal_overflow(post_id));

    for _ in 0..16 {
        send_key(&mut state, KeyCode::Right, Modifiers::SHIFT);
    }
    let after = render_to_string(&state, 80, 24)?;
    assert!(after.contains("TAIL_CODE"));
    assert!(after.contains("◂ ─") && after.contains("━ ▸"));
    Ok(())
}

#[test]
fn six_column_table_triggers_inline_scrollbar_instead_of_cramping_cells()
-> Result<(), Box<dyn std::error::Error>> {
    let six_col = "\
| Service | Region | Latency | Throughput | Owner | Notes |
| --- | --- | --- | --- | --- | --- |
| kchat-api | ch-gva-1 | 12ms | 4200 req/s | Platform | Primary production cluster |
";
    let (mut state, post_id) = setup_channel_state(six_col)?;
    let before = render_to_string(&state, 100, 24)?;
    assert!(state.stream.post_has_horizontal_overflow(post_id));
    assert!(before.contains('◂') && before.contains('▸'));
    assert!(!before.contains("Primary production cluster"));

    for _ in 0..12 {
        send_key(&mut state, KeyCode::Right, Modifiers::SHIFT);
    }
    let after = render_to_string(&state, 100, 24)?;
    assert!(after.contains("Primary production cluster"));
    Ok(())
}

#[test]
fn markdown_media_preview_caches_rows_across_scroll_frames_and_rebuilds_on_width_or_theme_change()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fmt::Write;

    let mut md = String::from("# Long Markdown Preview\n\n");
    for i in 0..40 {
        writeln!(md, "- Row {i}: **bold** and `code_{i}`")?;
    }
    md.push_str("\n```rust\nlet very_long_identifier = \"0123456789_0123456789_0123456789_0123456789_0123456789_TAIL\";\n```\n");

    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.open_overlay(Overlay::MediaPreview(Box::new(MediaPreviewState {
        request_id: 42,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "long.md".to_owned(),
        subtitle: "2 KB".to_owned(),
        content: MediaPreviewContent::Text {
            raw: md,
            scroll: 0,
            scroll_x: 0,
            is_markdown: true,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    })));

    // Render 20 frames while scrolling vertically and horizontally at constant (width, theme).
    for step in 0..20 {
        let _ = render_to_string(&state, 80, 24)?;
        if step % 2 == 0 {
            send_key(&mut state, KeyCode::Down, Modifiers::NONE);
        } else {
            send_key(&mut state, KeyCode::Right, Modifiers::NONE);
        }
    }

    let build_count = |s: &AppState| match &s.overlay {
        Overlay::MediaPreview(p) => p.text_cache.build_count(),
        _ => 0,
    };
    assert_eq!(
        build_count(&state),
        1,
        "scrolling at constant (width, theme) must reuse cached preview rows"
    );

    // Changing width must rebuild once.
    let _ = render_to_string(&state, 100, 24)?;
    assert_eq!(build_count(&state), 2);

    // Changing theme must rebuild once.
    state.theme = kerm_tui::Theme::monochrome();
    let _ = render_to_string(&state, 100, 24)?;
    assert_eq!(build_count(&state), 3);

    Ok(())
}

fn collect_preview_body_rgb_fgs(
    state: &AppState,
) -> Result<std::collections::HashSet<[u8; 3]>, Box<dyn std::error::Error>> {
    use ratatui::style::Color;

    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| super::draw(frame, state))?;
    let modal = state.layout.get().overlay_modal;
    let buf = terminal.backend().buffer();
    let mut colors = std::collections::HashSet::new();
    for y in (modal.y + 1)..modal.y.saturating_add(modal.height).saturating_sub(3) {
        for x in (modal.x + 2)..modal.x.saturating_add(modal.width).saturating_sub(2) {
            if let Color::Rgb(r, g, b) = buf[(x, y)].fg {
                colors.insert([r, g, b]);
            }
        }
    }
    Ok(colors)
}

#[test]
fn code_media_preview_highlights_with_syntect_respects_monochrome_and_caches_scrolls()
-> Result<(), Box<dyn std::error::Error>> {
    let code = "\
pub fn greet(name: &str) -> String {
    // Say hello to the workspace
    let count: usize = 42;
    format!(\"Hello, {name}! count={count} padding_0123456789_0123456789_0123456789_TAIL\")
}
";
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.open_overlay(Overlay::MediaPreview(Box::new(MediaPreviewState {
        request_id: 77,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "main.rs".to_owned(),
        subtitle: "196 B".to_owned(),
        content: MediaPreviewContent::Text {
            raw: code.to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: false,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    })));

    let highlighted_fgs = collect_preview_body_rgb_fgs(&state)?;
    assert!(
        highlighted_fgs.len() >= 2,
        "expected syntect RGB foreground colors in code preview at 80x24, got {highlighted_fgs:?}"
    );
    assert!(state.layout.get().overlay_max_scroll_x > 0);

    // Scrolling horizontally and vertically must hit MediaPreviewTextCache without rebuilding.
    send_key(&mut state, KeyCode::Right, Modifiers::NONE);
    send_key(&mut state, KeyCode::Down, Modifiers::NONE);
    let _ = render_to_string(&state, 80, 24)?;
    let build_count = |s: &AppState| match &s.overlay {
        Overlay::MediaPreview(p) => p.text_cache.build_count(),
        _ => 0,
    };
    assert_eq!(build_count(&state), 1);

    // Monochrome mode disables syntax foreground colors and rebuilds cache once.
    state.theme = kerm_tui::Theme::monochrome();
    let mono_fgs = collect_preview_body_rgb_fgs(&state)?;
    assert!(
        mono_fgs.is_empty(),
        "monochrome mode must not emit RGB syntax colors, got {mono_fgs:?}"
    );
    assert_eq!(build_count(&state), 2);
    Ok(())
}

#[test]
fn markdown_media_preview_still_renders_markdown_instead_of_raw_source()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.open_overlay(Overlay::MediaPreview(Box::new(MediaPreviewState {
        request_id: 78,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "notes.md".to_owned(),
        subtitle: "64 B".to_owned(),
        content: MediaPreviewContent::Text {
            raw: "# Release Notes\n\nShip **syntax** highlighting.".to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: true,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    })));

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("Release Notes"), "expected heading:\n{out}");
    assert!(
        !out.contains("# Release Notes"),
        "expected Markdown heading marker to be stripped:\n{out}"
    );
    assert!(out.contains("Ship syntax highlighting."));
    assert!(!out.contains("**syntax**"));
    Ok(())
}
