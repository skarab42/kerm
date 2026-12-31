//! TEA reducer tests for lazy inline Markdown image loading, cache updates, single-image `Space`
//! toggling, and multi-item collapsible picker flows.

use kerm_chat_api::models::post::{Post, PostList};
use kerm_chat_core::attachments::InlineImageEntry;
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::{
    RgbaFrame, Theme,
    event::{KeyCode, KeyEvent, Modifiers},
};
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, MediaAction, MediaEffect, PostAction, reduce};
use crate::{
    state::{AppState, FocusPane, Overlay, PostItemAction},
    test_helpers::ready_general_state,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid), Box<dyn std::error::Error>> {
    let (mut state, ch_id) = ready_general_state();
    let team_id = Uuid::from_u128(1);
    let me_id = Uuid::from_u128(0x0010);
    state.servers = vec![serde_json::from_value(json!({
        "id": team_id,
        "name": "acme",
        "display_name": "Acme",
        "team_id": team_id
    }))?];
    state.me = Some(serde_json::from_value(json!({
        "id": me_id,
        "user_id": 10,
        "username": "me"
    }))?);
    state.has_image_proxy = true;
    Ok((state, me_id, ch_id))
}

fn make_post(
    post_id: Uuid,
    ch_id: Uuid,
    user_id: Uuid,
    message: &str,
    metadata: &serde_json::Value,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": post_id,
        "channel_id": ch_id,
        "user_id": user_id,
        "message": message,
        "create_at": 1_700_000_000_000_u64,
        "metadata": metadata,
    }))
}

fn sample_frame(w: u32, h: u32) -> RgbaFrame {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[64, 128, 255, 255]);
    }
    RgbaFrame {
        width: w,
        height: h,
        rgba,
    }
}

fn load_channel_posts(state: &mut AppState, ch_id: Uuid, posts: Vec<Post>) -> Vec<Effect> {
    let request_id = state.next_posts_request_id();
    let mut order = Vec::with_capacity(posts.len());
    let mut map = std::collections::BTreeMap::new();
    for post in posts {
        order.push(post.id);
        map.insert(post.id, post);
    }
    let list = PostList {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    };
    reduce(
        state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: ch_id,
            request_id,
            posts: list,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    )
}

#[test]
fn channel_loaded_schedules_inline_image_loads_and_respects_monochrome() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let url = "https://cdn.example.com/chart.png";
    let post = make_post(
        Uuid::from_u128(100),
        ch_id,
        me_id,
        &format!("![Chart]({url})"),
        &json!({}),
    )?;

    let effects = load_channel_posts(&mut state, ch_id, vec![post.clone()]);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::LoadInlineImage {
            has_image_proxy: true,
            url: u,
            ..
        }) if u == url
    )));
    assert_eq!(
        state.inline_images.get(url),
        Some(&InlineImageEntry::Loading)
    );

    // Re-loading the same post must not re-schedule an already Loading URL.
    let dup_effects = load_channel_posts(&mut state, ch_id, vec![post.clone()]);
    assert!(
        !dup_effects
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadInlineImage { .. })))
    );

    // Monochrome (NO_COLOR) mode must skip scheduling inline image fetches.
    state.inline_images.clear();
    state.theme = Theme::monochrome();
    let mono_effects = load_channel_posts(&mut state, ch_id, vec![post]);
    assert!(
        !mono_effects
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadInlineImage { .. })))
    );
    assert!(state.inline_images.is_empty());
    Ok(())
}

#[test]
fn inline_image_loaded_updates_cache_and_fences_stale_generation() -> TestResult {
    let (mut state, _me_id, _ch_id) = seeded_state()?;
    let url = "https://cdn.example.com/pic.png";
    let frame = sample_frame(16, 16);
    let rev_before = state.stream.posts_revision;

    // Stale generation is ignored.
    let stale_gen = state.workspace_generation.wrapping_add(99);
    reduce(
        &mut state,
        Action::Media(MediaAction::InlineImageLoaded {
            generation: stale_gen,
            url: url.to_owned(),
            frame: Some(frame.clone()),
        }),
    );
    assert_eq!(state.inline_images.get(url), None);
    assert_eq!(state.stream.posts_revision, rev_before);

    // Matching generation stores Ready frame and invalidates stream.
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Media(MediaAction::InlineImageLoaded {
            generation,
            url: url.to_owned(),
            frame: Some(frame.clone()),
        }),
    );
    assert_eq!(
        state.inline_images.get(url),
        Some(&InlineImageEntry::Ready(frame))
    );
    assert!(state.stream.posts_revision > rev_before);

    // None frame marks Failed.
    let bad_url = "https://cdn.example.com/missing.png";
    reduce(
        &mut state,
        Action::Media(MediaAction::InlineImageLoaded {
            generation,
            url: bad_url.to_owned(),
            frame: None,
        }),
    );
    assert_eq!(
        state.inline_images.get(bad_url),
        Some(&InlineImageEntry::Failed)
    );
    Ok(())
}

#[test]
fn space_toggles_single_inline_image_and_retries_failed_on_reexpand() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(200);
    let url = "https://cdn.example.com/single.png";
    let post = make_post(
        post_id,
        ch_id,
        me_id,
        &format!("![Single]({url})"),
        &json!({}),
    )?;
    state.stream.buffer.posts.push(post);
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;
    state.inline_images.mark_failed(url);

    // First Space collapses the expanded image (no fetch effect).
    let collapse_effects = reduce(&mut state, key(KeyCode::Char(' ')));
    assert!(!state.media_collapse.is_image_expanded(post_id, url));
    assert_eq!(collapse_effects, Vec::new());

    // Second Space re-expands and retries the Failed entry.
    let expand_effects = reduce(&mut state, key(KeyCode::Char(' ')));
    assert!(state.media_collapse.is_image_expanded(post_id, url));
    assert_eq!(
        state.inline_images.get(url),
        Some(&InlineImageEntry::Loading)
    );
    assert!(expand_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::LoadInlineImage { url: u, .. }) if u == url
    )));
    Ok(())
}

#[test]
fn space_on_multi_image_post_opens_picker_and_toggles_selected_item() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(300);
    let url_a = "https://cdn.example.com/a.png";
    let url_b = "https://cdn.example.com/b.png";
    let post = make_post(
        post_id,
        ch_id,
        me_id,
        &format!("![First]({url_a}) ![Second]({url_b})"),
        &json!({}),
    )?;
    state.stream.buffer.posts.push(post);
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;

    // Space opens PostItemsPicker with ToggleCollapse and 2 items.
    let open_effects = reduce(&mut state, key(KeyCode::Char(' ')));
    assert_eq!(open_effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::PostItemsPicker(p)
            if p.action == PostItemAction::ToggleCollapse && p.items.len() == 2
    ));

    // Move down to second image and confirm with Enter.
    reduce(&mut state, key(KeyCode::Down));
    reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.media_collapse.is_image_expanded(post_id, url_a));
    assert!(!state.media_collapse.is_image_expanded(post_id, url_b));

    // Open picker again, select second image, and re-expand -> schedules LoadInlineImage for url_b.
    reduce(&mut state, key(KeyCode::Char(' ')));
    reduce(&mut state, key(KeyCode::Down));
    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(state.media_collapse.is_image_expanded(post_id, url_b));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::LoadInlineImage { url, .. }) if url == url_b
    )));
    Ok(())
}

#[test]
fn expand_command_and_pusher_preference_schedule_inline_image_loads() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(400);
    let url = "https://cdn.example.com/deferred.png";
    let post = make_post(
        post_id,
        ch_id,
        me_id,
        &format!("![Deferred]({url})"),
        &json!({}),
    )?;
    state.media_collapse.apply_global_command(true);

    // Loading channel while collapsed must NOT fetch the image.
    let effects = load_channel_posts(&mut state, ch_id, vec![post]);
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::LoadInlineImage { .. })))
    );

    // Running /expand schedules LoadInlineImage.
    state.composer.insert_str("/expand");
    let expand_effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(expand_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::LoadInlineImage { url: u, .. }) if u == url
    )));

    // Clear cache, collapse, then receive Pusher preference_changed -> collapse_previews: false.
    state.inline_images.clear();
    state.media_collapse.apply_global_command(true);
    let generation = state.workspace_generation;
    let pusher_effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: None,
                event_name: kerm_chat_rt::EVENT_PREFERENCE_CHANGED.to_owned(),
                data: Some(json!({
                    "preference": json!({
                        "user_id": me_id,
                        "category": "display_settings",
                        "name": "collapse_previews",
                        "value": "false"
                    }).to_string()
                })),
            },
        },
    );
    assert!(pusher_effects.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::LoadInlineImage { url: u, .. }) if u == url
    )));
    Ok(())
}
