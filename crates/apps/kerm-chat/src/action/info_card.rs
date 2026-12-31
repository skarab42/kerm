//! Post RHS info card (`props.card`) modal open, scroll, pan, and clipboard copy actions.

use kerm_chat_core::messages::{AuthorKind, resolve_author};
use kerm_tui::{ChordEventExt, CommonNavAction, DispatchOutcome, event::KeyEvent};
use rust_i18n::t;

use super::{
    Effect, MediaEffect, media::apply_clamped_scroll, messages_input::HORIZONTAL_SCROLL_STEP,
    params::CopyKind,
};
use crate::{
    format::sanitize_terminal_text,
    keymap::ChatMessagesAction,
    state::{AppState, InfoCardModalState, MediaPreviewTextCache, Overlay},
};

/// Opens [`Overlay::InfoCard`] for the selected post in the channel or thread stream, or shows a
/// localized notice when the post has no `props.card`.
pub(super) fn open_info_card_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(post) = state.selected_post(in_thread) else {
        return;
    };
    let Some(raw_markdown) = post.info_card().map(str::to_owned) else {
        state.set_info(t!("messages.info_card_empty").into_owned());
        return;
    };
    let resolved = resolve_author(post, state.me.as_ref(), &state.users);
    let raw_author = resolved.name.unwrap_or_else(|| match resolved.kind {
        AuthorKind::System => t!("messages.system_author").into_owned(),
        AuthorKind::User | AuthorKind::Bot => t!("messages.unknown_author").into_owned(),
    });
    let author = sanitize_terminal_text(&raw_author);
    let post_id = post.id;
    let create_at = post.create_at;
    let request_id = state.next_preview_request_id();
    state.open_overlay(Overlay::InfoCard(Box::new(InfoCardModalState {
        request_id,
        post_id,
        author,
        create_at,
        raw_markdown,
        scroll: 0,
        scroll_x: 0,
        text_cache: MediaPreviewTextCache::default(),
    })));
}

/// Handles keyboard input while [`Overlay::InfoCard`] is open.
pub(super) fn handle_info_card_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    use kerm_tui::TwoLayerAction::{First, Second};
    let DispatchOutcome::Matched(outcome) = state.keymap.common.chord.dispatch_key_pair(
        &state.keymap.common.nav,
        &state.keymap.messages,
        key,
    ) else {
        return Vec::new();
    };
    match outcome {
        First(CommonNavAction::Cancel) | Second(ChatMessagesAction::ViewInfoCard) => {
            state.dismiss_overlay();
        }
        First(nav) => apply_info_card_nav(state, nav),
        Second(ChatMessagesAction::Copy) => return copy_info_card_markdown(state),
        Second(ChatMessagesAction::ScrollLeft) => {
            scroll_info_card_x(state, -HORIZONTAL_SCROLL_STEP);
        }
        Second(ChatMessagesAction::ScrollRight) => {
            scroll_info_card_x(state, HORIZONTAL_SCROLL_STEP);
        }
        Second(_) => {}
    }
    Vec::new()
}

fn apply_info_card_nav(state: &mut AppState, nav: CommonNavAction) {
    match nav {
        CommonNavAction::MoveLeft => scroll_info_card_x(state, -HORIZONTAL_SCROLL_STEP),
        CommonNavAction::MoveRight => scroll_info_card_x(state, HORIZONTAL_SCROLL_STEP),
        CommonNavAction::MoveUp => scroll_info_card(state, -1),
        CommonNavAction::MoveDown => scroll_info_card(state, 1),
        CommonNavAction::PageUp => scroll_info_card(state, -10),
        CommonNavAction::PageDown => scroll_info_card(state, 10),
        CommonNavAction::HalfPageUp => scroll_info_card(state, -5),
        CommonNavAction::HalfPageDown => scroll_info_card(state, 5),
        CommonNavAction::JumpTop => set_info_card_scroll(state, 0),
        CommonNavAction::JumpBottom => set_info_card_scroll(state, u16::MAX),
        _ => {}
    }
}

fn set_info_card_scroll(state: &mut AppState, target: u16) {
    let max_scroll = state.layout.get().overlay_max_scroll;
    if let Overlay::InfoCard(card) = &mut state.overlay {
        card.scroll = target.min(max_scroll);
    }
}

/// Vertically scrolls the active [`Overlay::InfoCard`] by `delta` lines.
pub(super) fn scroll_info_card(state: &mut AppState, delta: i16) {
    scroll_info_card_axis(state, delta, false);
}

/// Horizontally pans the active [`Overlay::InfoCard`] by `delta` columns.
pub(super) fn scroll_info_card_x(state: &mut AppState, delta: i16) {
    scroll_info_card_axis(state, delta, true);
}

fn scroll_info_card_axis(state: &mut AppState, delta: i16, horizontal: bool) {
    let regions = state.layout.get();
    let max = if horizontal {
        regions.overlay_max_scroll_x
    } else {
        regions.overlay_max_scroll
    };
    if let Overlay::InfoCard(card) = &mut state.overlay {
        let target = if horizontal {
            &mut card.scroll_x
        } else {
            &mut card.scroll
        };
        *target = apply_clamped_scroll(*target, delta, max);
    }
}

fn copy_info_card_markdown(state: &AppState) -> Vec<Effect> {
    let Overlay::InfoCard(card) = &state.overlay else {
        return Vec::new();
    };
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text: card.raw_markdown.clone(),
        kind: CopyKind::InfoCard,
    })]
}
