//! TEA unit tests for `/collapse`, `/expand`, live preference sync, proxy-first `MediaPreview`,
//! `OpenGraph` embed `Space` toggling, and contextual help bar hints.

use kerm_chat_api::models::post::Post;
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, MediaEffect, PostEffect, WorkspaceAction, WorkspaceSnapshot,
    params::SetCollapsePreviewsParams, reduce,
};
use crate::{
    state::{AppState, BannerKind, FocusPane, Overlay, PreviewSource},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
}

fn type_and_enter(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.insert_str(text);
    reduce(state, key(KeyCode::Enter))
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
    Ok((state, me_id, ch_id))
}

fn og_post(post_id: Uuid, ch_id: Uuid, user_id: Uuid) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": post_id,
        "channel_id": ch_id,
        "user_id": user_id,
        "message": "Check this https://example.com",
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "embeds": [{
                "type": "opengraph",
                "url": "https://example.com",
                "data": {
                    "title": "Example Title",
                    "site_name": "Example",
                    "images": [{ "url": "https://cdn.example.com/thumb.png" }]
                }
            }]
        }
    }))
}

#[test]
fn workspace_snapshot_initializes_and_resets_image_proxy_and_collapse_state() -> TestResult {
    let (mut state, _, _) = seeded_state()?;
    let me = state.me.clone().ok_or("missing me")?;
    let mut snapshot = WorkspaceSnapshot::minimal(state.servers.clone(), me);
    snapshot.has_image_proxy = true;
    snapshot.collapse_previews = true;
    let gen_id = state.workspace_generation;

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation: gen_id,
            snapshot: Box::new(snapshot),
        }),
    );
    assert!(state.has_image_proxy);
    assert!(state.media_collapse.default_collapsed());

    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::LoggedOut {
            generation: gen_id,
            message: "Signed out".to_owned(),
            is_error: false,
            env_path_display: ".env".to_owned(),
        }),
    );
    assert!(!state.has_image_proxy);
    assert!(!state.media_collapse.default_collapsed());
    Ok(())
}

#[test]
fn collapse_command_clears_overrides_and_invalidates_streams() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(0x1001);
    state.open_thread(ch_id, og_post(post_id, ch_id, me_id)?);
    state.focus = FocusPane::Composer;

    assert!(!state.media_collapse.toggle_embed(post_id));
    let main_rev_0 = state.stream.posts_revision;
    let thread_rev_0 = state
        .thread
        .as_deref()
        .map(|t| t.stream.posts_revision)
        .ok_or("missing thread")?;

    let fx = type_and_enter(&mut state, "/collapse");
    assert!(state.media_collapse.default_collapsed());
    assert!(!state.media_collapse.is_embed_expanded(post_id));
    assert!(state.stream.posts_revision > main_rev_0);
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.stream.posts_revision > thread_rev_0)
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Info, t!("cmd.previews_collapsed").as_ref()))
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetCollapsePreviews(SetCollapsePreviewsParams {
            generation,
            user_id,
            collapsed: true,
            previous: false,
            ..
        })) if *generation == state.workspace_generation && *user_id == me_id
    )));
    Ok(())
}

#[test]
fn collapse_failure_rolls_back_matching_generation_and_thread_expand_resets_overrides() -> TestResult
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(0x1002);
    state.open_thread(ch_id, og_post(post_id, ch_id, me_id)?);
    state.media_collapse.apply_global_command(true);

    let stale_rev = state.stream.posts_revision;
    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CollapsePreviewsUpdateFailed {
            generation: gen_id + 9,
            previous: false,
            message: "stale".to_owned(),
        }),
    );
    assert!(state.media_collapse.default_collapsed());
    assert_eq!(state.stream.posts_revision, stale_rev);

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CollapsePreviewsUpdateFailed {
            generation: gen_id,
            previous: false,
            message: "network error".to_owned(),
        }),
    );
    assert!(!state.media_collapse.default_collapsed());
    assert!(state.stream.posts_revision > stale_rev);
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Error, "network error"))
    );

    assert!(!state.media_collapse.toggle_embed(post_id));
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("/expand");
    let thread_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(!state.media_collapse.default_collapsed());
    assert!(state.media_collapse.is_embed_expanded(post_id));
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Info, t!("cmd.previews_expanded").as_ref()))
    );
    assert!(thread_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetCollapsePreviews(SetCollapsePreviewsParams {
            collapsed: false,
            previous: false,
            ..
        }))
    )));
    Ok(())
}

fn dispatch_pref_event(state: &mut AppState, event_name: &str, data: serde_json::Value) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: None,
                event_name: event_name.to_owned(),
                data: Some(data),
            },
        },
    );
}

#[test]
fn realtime_preference_events_sync_collapse_previews_and_invalidate_streams() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    state.open_thread(ch_id, og_post(Uuid::from_u128(0x2002), ch_id, me_id)?);

    let rev_before = state.stream.posts_revision;
    let thread_rev_before = state
        .thread
        .as_deref()
        .map(|t| t.stream.posts_revision)
        .ok_or("missing thread")?;

    let pref = json!({
        "user_id": me_id,
        "category": "display_settings",
        "name": "collapse_previews",
        "value": "true"
    });
    dispatch_pref_event(
        &mut state,
        "preference_changed",
        json!({ "preference": pref.to_string() }),
    );
    assert!(state.media_collapse.default_collapsed());
    assert!(state.stream.posts_revision > rev_before);
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.stream.posts_revision > thread_rev_before)
    );

    let rev_after_on = state.stream.posts_revision;
    dispatch_pref_event(
        &mut state,
        "preferences_deleted",
        json!({ "preferences": [pref] }),
    );
    assert!(!state.media_collapse.default_collapsed());
    assert!(state.stream.posts_revision > rev_after_on);
    Ok(())
}

#[test]
fn media_preview_and_gallery_navigation_thread_has_image_proxy() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    state.has_image_proxy = true;
    let post_id = Uuid::from_u128(0x3003);
    let post: Post = serde_json::from_value(json!({
        "id": post_id,
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "![a](https://cdn.example.com/a.png) ![b](https://cdn.example.com/b.png)",
        "create_at": 1_700_000_000_000_u64
    }))?;
    state.stream.buffer.posts.push(post);
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;

    let open_fx = reduce(&mut state, key(KeyCode::Char('v')));
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    assert!(matches!(
        open_fx.as_slice(),
        [Effect::Media(MediaEffect::LoadPreview {
            has_image_proxy: true,
            source: PreviewSource::ExternalImage { url },
            ..
        })] if url == "https://cdn.example.com/a.png"
    ));

    // Navigating right in the gallery also forwards `has_image_proxy: true`.
    let nav_fx = reduce(&mut state, key(KeyCode::Right));
    assert!(matches!(
        nav_fx.as_slice(),
        [Effect::Media(MediaEffect::LoadPreview {
            has_image_proxy: true,
            source: PreviewSource::ExternalImage { url },
            ..
        })] if url == "https://cdn.example.com/b.png"
    ));
    Ok(())
}

#[test]
fn space_toggles_opengraph_embed_in_main_and_thread_and_updates_help_hints() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(0x4004);
    let post = og_post(post_id, ch_id, me_id)?;
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;

    // Initially expanded -> help bar shows `Space Collapse`.
    let screen_expanded = render_app_to_string(&state, 160, 30)?;
    assert!(
        screen_expanded.contains(&format!("Space {}", t!("help.collapse_preview"))),
        "expected Space Collapse hint:\n{screen_expanded}"
    );

    let rev_0 = state.stream.posts_revision;
    let _ = reduce(&mut state, key(KeyCode::Char(' ')));
    assert!(!state.media_collapse.is_embed_expanded(post_id));
    assert!(state.stream.posts_revision > rev_0);

    // Collapsed -> help bar shows `Space Expand`.
    let screen_collapsed = render_app_to_string(&state, 160, 30)?;
    assert!(
        screen_collapsed.contains(&format!("Space {}", t!("help.expand_preview"))),
        "expected Space Expand hint:\n{screen_collapsed}"
    );

    // Toggling inside ThreadMessages re-expands the embed.
    state.open_thread(ch_id, post);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(post_id);
    }
    state.focus = FocusPane::ThreadMessages;
    let _ = reduce(&mut state, key(KeyCode::Char(' ')));
    assert!(state.media_collapse.is_embed_expanded(post_id));
    Ok(())
}
