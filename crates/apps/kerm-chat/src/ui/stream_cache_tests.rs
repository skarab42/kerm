//! Discriminating tests for per-post Markdown + `syntect` + wrap caching in [`super::stream`].

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::{HyperlinkRegion, ThemePreset};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
use uuid::Uuid;

use crate::state::{AppState, FocusPane, LoadStatus, MessageRenderCache};

type RenderedFrame = (Buffer, Vec<HyperlinkRegion>);

fn render_frame(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<RenderedFrame, Box<dyn std::error::Error>> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| super::draw(frame, state))?;
    let buf = terminal.backend().buffer().clone();
    let links = state.hyperlink_regions.borrow().clone();
    Ok((buf, links))
}

fn buffer_to_string(buf: &Buffer) -> String {
    buffer_rect_to_string(buf, buf.area)
}

fn buffer_rect_to_string(buf: &Buffer, area: ratatui::layout::Rect) -> String {
    (area.y..area.bottom())
        .map(|y| {
            (area.x..area.right())
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn make_code_post(idx: u128, channel_id: Uuid, marker: &str) -> Result<Post, serde_json::Error> {
    let message = format!(
        "Post **{marker}** with [docs](https://example.com/{marker}):\n```rust\n\
         let payload = \"START_{marker}_0123456789_0123456789_0123456789_0123456789_0123456789_0123456789_TAIL_{marker}\";\n\
         ```"
    );
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(idx),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(100 + idx),
        "message": message,
        "create_at": 1_765_026_000_000_u64 + u64::try_from(idx).unwrap_or(0) * 1_000,
    }))
}

fn setup_channel_with_posts(count: usize) -> Result<AppState, Box<dyn std::error::Error>> {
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
    state.focus = FocusPane::Messages;

    let mut posts = Vec::with_capacity(count);
    for i in 1..=count {
        posts.push(make_code_post(i as u128, ch_id, &format!("P{i:02}"))?);
    }
    state.stream.selected_post_id = posts.first().map(|p| p.id);
    state.stream.buffer.posts = posts;
    state.stream.bump_revision();
    Ok(state)
}

fn parse_count(state: &AppState) -> usize {
    state
        .stream
        .render_cache
        .borrow()
        .post_markdown
        .parse_count()
}

fn cached_post_count(state: &AppState) -> usize {
    state
        .stream
        .render_cache
        .borrow()
        .post_markdown
        .cached_post_count()
}

fn assert_matches_cold_render(
    state: &AppState,
    width: u16,
    height: u16,
    cached_buf: &Buffer,
    cached_links: &[HyperlinkRegion],
) -> Result<(), Box<dyn std::error::Error>> {
    *state.stream.render_cache.borrow_mut() = MessageRenderCache::default();
    let (cold_buf, cold_links) = render_frame(state, width, height)?;
    assert_eq!(
        cached_buf, &cold_buf,
        "cached frame diverged from cold frame"
    );
    assert_eq!(
        cached_links, cold_links,
        "cached OSC 8 hyperlink regions diverged from cold frame"
    );
    Ok(())
}

#[test]
fn selection_focus_and_hscroll_reuse_cached_markdown_with_identical_output()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_channel_with_posts(12)?;
    state.osc8_hyperlinks = true;

    let (initial_buf, _) = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 12);
    assert_eq!(cached_post_count(&state), 12);
    assert!(buffer_to_string(&initial_buf).contains("START_P12"));

    // Advance selection 10 times across buffered posts: zero Markdown/syntect rebuilds.
    for i in 1..=10 {
        state.stream.selected_post_id = Some(state.stream.buffer.posts[i].id);
        let _ = render_frame(&state, 80, 24)?;
    }
    assert_eq!(parse_count(&state), 12);

    // Toggle focus between Messages and Composer: zero rebuilds, selection bar toggles.
    let target_post_id = state.stream.buffer.posts[11].id;
    state.stream.selected_post_id = Some(target_post_id);
    let (focused_buf, _) = render_frame(&state, 80, 24)?;
    let msg_rect = state.layout.get().messages;
    assert!(buffer_rect_to_string(&focused_buf, msg_rect).contains("  ┃ "));

    state.focus = FocusPane::Composer;
    let (unfocused_buf, _) = render_frame(&state, 80, 24)?;
    assert!(!buffer_rect_to_string(&unfocused_buf, msg_rect).contains("  ┃ "));

    state.focus = FocusPane::Messages;
    let _ = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 12);

    // Horizontally scroll 1 post 10 times (right 8 times to tail, then left 2 times): zero rebuilds.
    assert!(state.stream.post_has_horizontal_overflow(target_post_id));
    for _ in 0..8 {
        assert!(state.stream.scroll_post_horizontal(target_post_id, 6));
        let _ = render_frame(&state, 80, 24)?;
    }
    let max_x = state.stream.post_max_scroll_x(target_post_id);
    assert!(state.stream.set_post_scroll_x(target_post_id, max_x));
    let (scrolled_right_buf, scrolled_right_links) = render_frame(&state, 80, 24)?;
    assert!(buffer_to_string(&scrolled_right_buf).contains("TAIL_P12"));
    assert_eq!(parse_count(&state), 12);

    for _ in 0..2 {
        assert!(state.stream.scroll_post_horizontal(target_post_id, -6));
        let _ = render_frame(&state, 80, 24)?;
    }
    assert_eq!(parse_count(&state), 12);

    // Re-verify bit-for-bit buffer + OSC 8 link equality against a fresh cold render.
    let (cached_buf, cached_links) = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 12);
    assert_matches_cold_render(&state, 80, 24, &cached_buf, &cached_links)?;
    assert_ne!(scrolled_right_links.len(), 0);
    Ok(())
}

#[test]
fn post_edit_reparses_only_edited_post_and_eviction_bounds_cache()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_channel_with_posts(10)?;
    let _ = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 10);
    assert_eq!(cached_post_count(&state), 10);

    // Edit 1 post: only that 1 post re-parses (9 hits + 1 miss).
    let edited = &mut state.stream.buffer.posts[9];
    edited.message = "Updated body with `inline_code` and EDITED_MARKER".to_owned();
    edited.edit_at = Some(1_765_026_999_000);
    state.stream.bump_revision();

    let (after_edit_buf, _) = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 11);
    assert!(buffer_to_string(&after_edit_buf).contains("EDITED_MARKER"));

    // Evict 4 posts from the buffer: cache shrinks to remaining 6 with zero re-parses.
    state.stream.buffer.posts.drain(0..4);
    state.stream.bump_revision();
    let _ = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 11);
    assert_eq!(cached_post_count(&state), 6);
    Ok(())
}

#[test]
fn width_theme_and_osc8_changes_invalidate_cache_with_identical_output()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_channel_with_posts(4)?;
    let _ = render_frame(&state, 80, 24)?;
    assert_eq!(parse_count(&state), 4);

    // Width change invalidates all 4 posts.
    let _ = render_frame(&state, 100, 24)?;
    assert_eq!(parse_count(&state), 8);

    // Theme switch invalidates all 4 posts and renders identically to a cold frame.
    state.apply_theme_name("tokyo-night");
    let (themed_buf, themed_links) = render_frame(&state, 100, 24)?;
    assert_eq!(parse_count(&state), 12);
    assert_matches_cold_render(&state, 100, 24, &themed_buf, &themed_links)?;

    // Cold render reset the cache (4 parses); toggling OSC 8 invalidates all 4 again.
    assert_eq!(parse_count(&state), 4);
    state.osc8_hyperlinks = true;
    let (osc8_buf, osc8_links) = render_frame(&state, 100, 24)?;
    assert_eq!(parse_count(&state), 8);
    assert_ne!(osc8_links.len(), 0);
    assert_matches_cold_render(&state, 100, 24, &osc8_buf, &osc8_links)?;
    Ok(())
}

#[test]
fn thread_stream_reuses_cached_markdown_on_selection_hscroll_and_spinner_ticks()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_channel_with_posts(4)?;
    let ch_id = state.active_channel_id.ok_or("missing active channel")?;
    let root = state.stream.buffer.posts[0].clone();
    let replies = state.stream.buffer.posts[1..].to_vec();
    let _ = state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = std::iter::once(root.clone()).chain(replies).collect();
        thread.stream.selected_post_id = Some(root.id);
        thread.session.loading = false;
        thread.stream.bump_revision();
    }
    state.focus = FocusPane::ThreadMessages;

    let _ = render_frame(&state, 120, 36)?;
    let thread_parses = |s: &AppState| {
        s.thread.as_deref().map_or(0, |t| {
            t.stream.render_cache.borrow().post_markdown.parse_count()
        })
    };
    assert_eq!(thread_parses(&state), 4);

    // Move selection across thread posts, scroll horizontally, and tick loading spinner.
    for idx in 1..4 {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.stream.selected_post_id = Some(thread.stream.buffer.posts[idx].id);
        }
        let _ = render_frame(&state, 120, 36)?;
    }
    if let Some(thread) = state.thread.as_deref_mut() {
        let target = thread.stream.buffer.posts[3].id;
        assert!(thread.stream.scroll_post_horizontal(target, 6));
        thread.session.loading = true;
    }
    for tick in 1..=3 {
        state.spinner_frame = tick;
        let _ = render_frame(&state, 120, 36)?;
    }
    assert_eq!(thread_parses(&state), 4);
    Ok(())
}
