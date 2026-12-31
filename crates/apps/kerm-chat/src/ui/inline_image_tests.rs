//! Deterministic `TestBackend` rendering tests for inline Markdown images at `80×24` and `120×36`.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::attachments::{CollapsiblePostItem, extract_markdown_images};
use kerm_tui::{RgbaFrame, Theme};
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use crate::{
    state::{AppState, FocusPane, Overlay, PostItemAction, PostItemsPickerState, PostPickerItem},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_image_post(
    post_id: Uuid,
    ch_id: Uuid,
    message: &str,
    metadata: &serde_json::Value,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": post_id,
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(0x0010),
        "message": message,
        "create_at": 1_700_000_000_000_u64,
        "metadata": metadata,
    }))
}

fn solid_rgba_frame(width: u32, height: u32) -> RgbaFrame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = u8::try_from((x * 7) % 256).unwrap_or(120);
            let g = u8::try_from((y * 11) % 256).unwrap_or(180);
            rgba.extend_from_slice(&[r, g, 200, 255]);
        }
    }
    RgbaFrame {
        width,
        height,
        rgba,
    }
}

fn count_halfblock_rows(rendered: &str) -> usize {
    rendered
        .lines()
        .filter(|line| line.contains('▀') || line.contains('▄'))
        .count()
}

fn setup_state_with_post(post: Post) -> (AppState, Uuid) {
    let (mut state, ch_id) = ready_general_state();
    let post_id = post.id;
    state.stream.buffer.posts.push(post);
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;
    state.invalidate_streams();
    (state, ch_id)
}

#[test]
fn expanded_inline_image_renders_bounded_halfblocks_at_80x24_and_120x36() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let post_id = Uuid::from_u128(10);
    let url = "https://cdn.example.com/architecture.png";
    let post = make_image_post(
        post_id,
        ch_id,
        &format!("![Arch Diagram]({url})"),
        &json!({}),
    )?;
    let (mut state, _) = setup_state_with_post(post);
    // Tall 40×40 image forces height clamping to 5 rows at 80×24 and 8 rows at 120×36.
    state
        .inline_images
        .mark_loaded(url, solid_rgba_frame(40, 40));

    let compact = render_app_to_string(&state, 80, 24)?;
    assert!(compact.contains("▾ 🖼 Arch Diagram (40x40)"));
    assert_eq!(count_halfblock_rows(&compact), 5);
    assert!(compact.contains(&format!("Space {}", t!("help.collapse_preview"))));

    let wide = render_app_to_string(&state, 120, 36)?;
    assert!(wide.contains("▾ 🖼 Arch Diagram (40x40)"));
    assert_eq!(count_halfblock_rows(&wide), 8);
    Ok(())
}

#[test]
fn collapsed_loading_failed_and_monochrome_states_render_cleanly() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let post_id = Uuid::from_u128(20);
    let url = "https://cdn.example.com/status.png";
    let post = make_image_post(
        post_id,
        ch_id,
        &format!("![Status]({url})"),
        &json!({
            "images": {
                url: { "width": 640, "height": 480, "format": "png" }
            }
        }),
    )?;
    let (mut state, _) = setup_state_with_post(post);
    state.reduced_motion = true;

    // Loading state renders static `· ⋯ Loading…` and no half-blocks.
    assert!(state.inline_images.begin_load(url));
    state.invalidate_streams();
    let loading = render_app_to_string(&state, 80, 24)?;
    assert!(loading.contains("▾ 🖼 Status (640x480)"));
    assert!(loading.contains(&format!("· ⋯ {}", t!("media.inline_loading"))));
    assert_eq!(count_halfblock_rows(&loading), 0);

    // Failed state renders `· Preview unavailable`.
    state.inline_images.mark_failed(url);
    state.invalidate_streams();
    let failed = render_app_to_string(&state, 120, 36)?;
    assert!(failed.contains("▾ 🖼 Status (640x480)"));
    assert!(failed.contains(&format!("· {}", t!("media.inline_failed"))));
    assert_eq!(count_halfblock_rows(&failed), 0);

    // Collapsed state renders compact single row `┃ ▸ 🖼 Status (640x480)` and `Space Expand`.
    state.media_collapse.toggle_image(post_id, url);
    state.invalidate_streams();
    let collapsed = render_app_to_string(&state, 80, 24)?;
    assert!(collapsed.contains("┃ ▸ 🖼 Status (640x480)"));
    assert!(collapsed.contains(&format!("Space {}", t!("help.expand_preview"))));
    assert_eq!(count_halfblock_rows(&collapsed), 0);

    // NO_COLOR monochrome fallback: expanded with Ready frame renders header `(WxH)` and 0 half-blocks.
    state.media_collapse.toggle_image(post_id, url);
    state
        .inline_images
        .mark_loaded(url, solid_rgba_frame(32, 32));
    state.theme = Theme::monochrome();
    state.invalidate_streams();
    let mono = render_app_to_string(&state, 120, 36)?;
    assert!(mono.contains("▾ 🖼 Status (32x32)"));
    assert_eq!(count_halfblock_rows(&mono), 0);
    Ok(())
}

#[test]
fn multi_item_toggle_picker_and_mixed_help_hint_render_at_80x24() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let post_id = Uuid::from_u128(30);
    let url_a = "https://cdn.example.com/one.png";
    let url_b = "https://cdn.example.com/two.png";
    let post = make_image_post(
        post_id,
        ch_id,
        &format!("![One]({url_a}) ![Two]({url_b})"),
        &json!({}),
    )?;
    let imgs = extract_markdown_images(&post);
    assert_eq!(imgs.len(), 2);

    let (mut state, _) = setup_state_with_post(post);
    state.media_collapse.toggle_image(post_id, url_b);
    state.invalidate_streams();

    // Mixed expanded/collapsed state shows `Space Toggle`.
    let mixed = render_app_to_string(&state, 80, 24)?;
    assert!(mixed.contains(&format!("Space {}", t!("help.toggle_preview"))));

    // Opening PostItemsPicker with ToggleCollapse renders both indicators and states cleanly at 80×24.
    state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
        action: PostItemAction::ToggleCollapse,
        items: vec![
            PostPickerItem::CollapsibleMedia {
                post_id,
                in_thread: false,
                item: CollapsiblePostItem::Image(imgs[0].clone()),
                expanded: true,
            },
            PostPickerItem::CollapsibleMedia {
                post_id,
                in_thread: false,
                item: CollapsiblePostItem::Image(imgs[1].clone()),
                expanded: false,
            },
        ],
        selected: 0,
    })));
    let modal = render_app_to_string(&state, 80, 24)?;
    assert!(modal.contains(&t!("post_items_picker.title_toggle_media", count = 2).into_owned()));
    assert!(modal.contains("▾ 🖼 One"));
    assert!(modal.contains("▸ 🖼 Two"));
    assert!(modal.contains(&t!("post_items_picker.state_expanded").into_owned()));
    assert!(modal.contains(&t!("post_items_picker.state_collapsed").into_owned()));
    Ok(())
}
