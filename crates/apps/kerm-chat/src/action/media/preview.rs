//! Keyboard, gallery, and vertical/horizontal scroll handlers for the `MediaPreview` overlay.

use kerm_tui::{ChordEventExt, CommonNavAction, DispatchOutcome, event::KeyEvent};
use rust_i18n::t;

use super::{build_preview_item_spec, trigger_preview_open};
use crate::{
    action::{Effect, MediaEffect, messages_input::HORIZONTAL_SCROLL_STEP, params::CopyKind},
    keymap::ChatMessagesAction,
    state::{AppState, MediaPreviewContent, Overlay},
};

/// Handles keyboard input inside the centered media preview modal (`v`).
pub(in crate::action) fn handle_media_preview_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    match state.keymap.common.chord.dispatch_key_pair(
        &state.keymap.common.nav,
        &state.keymap.messages,
        key,
    ) {
        DispatchOutcome::Matched(
            kerm_tui::TwoLayerAction::First(CommonNavAction::Cancel)
            | kerm_tui::TwoLayerAction::Second(ChatMessagesAction::PreviewMedia),
        ) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::First(nav)) => {
            apply_media_preview_nav(state, nav)
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(ChatMessagesAction::Copy)) => {
            copy_media_preview_text(state)
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatMessagesAction::OpenMedia,
        )) => trigger_preview_open(state, true),
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatMessagesAction::SaveMedia,
        )) => trigger_preview_open(state, false),
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatMessagesAction::ScrollLeft,
        )) => {
            scroll_media_preview_x(state, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatMessagesAction::ScrollRight,
        )) => {
            scroll_media_preview_x(state, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_media_preview_nav(state: &mut AppState, nav: CommonNavAction) -> Vec<Effect> {
    let single_item = matches!(
        &state.overlay,
        Overlay::MediaPreview(preview) if preview.gallery.len() <= 1
    );
    match nav {
        CommonNavAction::MoveLeft if single_item => {
            scroll_media_preview_x(state, -HORIZONTAL_SCROLL_STEP);
        }
        CommonNavAction::MoveRight if single_item => {
            scroll_media_preview_x(state, HORIZONTAL_SCROLL_STEP);
        }
        CommonNavAction::MoveLeft => return step_media_preview_gallery(state, -1),
        CommonNavAction::MoveRight => return step_media_preview_gallery(state, 1),
        CommonNavAction::MoveUp => scroll_media_preview(state, -1),
        CommonNavAction::MoveDown => scroll_media_preview(state, 1),
        CommonNavAction::PageUp => scroll_media_preview(state, -10),
        CommonNavAction::PageDown => scroll_media_preview(state, 10),
        CommonNavAction::HalfPageUp => scroll_media_preview(state, -5),
        CommonNavAction::HalfPageDown => scroll_media_preview(state, 5),
        CommonNavAction::JumpTop => set_media_preview_scroll(state, 0),
        CommonNavAction::JumpBottom => set_media_preview_scroll(state, u16::MAX),
        _ => {}
    }
    Vec::new()
}

fn step_media_preview_gallery(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Vec::new();
    };
    if preview.gallery.len() <= 1 {
        return Vec::new();
    }
    let Some(next_idx) = kerm_tui::wrap_index(preview.gallery_index, delta, preview.gallery.len())
    else {
        return Vec::new();
    };
    let Some(item) = preview.gallery.get(next_idx) else {
        return Vec::new();
    };
    let spec = build_preview_item_spec(item);
    let subdomain = preview.subdomain.clone();
    let request_id = state.next_preview_request_id();
    if let Overlay::MediaPreview(preview) = &mut state.overlay {
        preview.gallery_index = next_idx;
        preview.request_id = request_id;
        preview.title = spec.title;
        preview.subtitle = spec.subtitle;
        preview.content = MediaPreviewContent::Loading;
        preview.text_cache.clear();
        preview.open_file = spec.open_file;
        preview.open_url = spec.open_url;
    }
    vec![Effect::Media(MediaEffect::LoadPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        has_image_proxy: state.has_image_proxy,
        source: spec.source,
    })]
}

fn set_media_preview_scroll(state: &mut AppState, target: u16) {
    let max_scroll = state.layout.get().overlay_max_scroll;
    if let Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Text { scroll, .. } = &mut preview.content
    {
        *scroll = target.min(max_scroll);
    }
}

pub(in crate::action) fn scroll_media_preview(state: &mut AppState, delta: i16) {
    scroll_media_preview_axis(state, delta, false);
}

pub(in crate::action) fn scroll_media_preview_x(state: &mut AppState, delta: i16) {
    scroll_media_preview_axis(state, delta, true);
}

fn scroll_media_preview_axis(state: &mut AppState, delta: i16, horizontal: bool) {
    let regions = state.layout.get();
    let max = if horizontal {
        regions.overlay_max_scroll_x
    } else {
        regions.overlay_max_scroll
    };
    if let Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Text {
            scroll, scroll_x, ..
        } = &mut preview.content
    {
        let target = if horizontal { scroll_x } else { scroll };
        *target = apply_clamped_scroll(*target, delta, max);
    }
}

pub(in crate::action) fn apply_clamped_scroll(current: u16, delta: i16, max: u16) -> u16 {
    if delta < 0 {
        current.min(max).saturating_sub(delta.unsigned_abs())
    } else {
        current.saturating_add(delta.unsigned_abs()).min(max)
    }
}

fn copy_media_preview_text(state: &mut AppState) -> Vec<Effect> {
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Vec::new();
    };
    let MediaPreviewContent::Text { raw, .. } = &preview.content else {
        return Vec::new();
    };
    if raw.is_empty() {
        state.set_info(t!("media.preview_copy_empty").into_owned());
        return Vec::new();
    }
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text: raw.clone(),
        kind: CopyKind::PreviewContent,
    })]
}
