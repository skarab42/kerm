//! Keyboard and toggle handlers for the `r` emoji reaction picker modal.

use kerm_tui::wrap_index;
use uuid::Uuid;

use super::{Effect, PostEffect, params::ReactionParams};
use crate::state::{AppState, Overlay, ReactionPickerState, filtered_reactions_for_post};

/// Opens the reaction picker modal for the selected post in the channel or thread stream.
pub(super) fn open_reaction_picker_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(post) = state.selected_post(in_thread) else {
        return;
    };
    if post.is_ephemeral() {
        state.set_info(rust_i18n::t!("messages.ephemeral_action_unsupported").into_owned());
        return;
    }
    let post_id = post.id;
    state.open_overlay(Overlay::ReactionPicker(ReactionPickerState {
        post_id,
        query: String::new(),
        selected: 0,
    }));
}

pub(super) fn move_reaction_picker(state: &mut AppState, delta: isize) {
    let Overlay::ReactionPicker(rp) = &state.overlay else {
        return;
    };
    let active = state.my_reaction_names(rp.post_id);
    let count = filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis).len();
    let selected = rp.selected;
    if let (Overlay::ReactionPicker(rp), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        rp.selected = idx;
    }
}

pub(super) fn confirm_reaction_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::ReactionPicker(rp) = state.take_overlay() else {
        return Vec::new();
    };
    let active = state.my_reaction_names(rp.post_id);
    let entries = filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis);
    let Some(chosen) = entries.get(rp.selected) else {
        return Vec::new();
    };
    toggle_reaction(state, rp.post_id, chosen.shortcode.clone())
}

pub(super) fn toggle_reaction(state: &AppState, post_id: Uuid, emoji_name: String) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let params = ReactionParams {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        post_id,
        emoji_name,
    };
    if state.has_my_reaction(post_id, &params.emoji_name) {
        vec![Effect::Post(PostEffect::RemoveReaction(params))]
    } else {
        vec![Effect::Post(PostEffect::AddReaction(params))]
    }
}
