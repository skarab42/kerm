//! Keyboard and toggle handlers for the `r` emoji reaction picker modal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use super::Effect;
use crate::{
    state::{AppState, Overlay},
    ui::reaction_picker::filtered_reactions_for_post,
};

pub(super) fn handle_reaction_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Enter => confirm_reaction_picker(state),
        KeyCode::Up => {
            move_reaction_picker(state, -1);
            Vec::new()
        }
        KeyCode::Down => {
            move_reaction_picker(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_reaction_picker(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_reaction_picker(state, 1);
            Vec::new()
        }
        KeyCode::Char('u') if ctrl => {
            if let Overlay::ReactionPicker(rp) = &mut state.overlay {
                rp.query.clear();
                rp.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Backspace => {
            if let Overlay::ReactionPicker(rp) = &mut state.overlay {
                rp.query.pop();
                rp.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
            if let Overlay::ReactionPicker(rp) = &mut state.overlay {
                rp.query.push(ch);
                rp.selected = 0;
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn move_reaction_picker(state: &mut AppState, delta: isize) {
    let Overlay::ReactionPicker(rp) = &state.overlay else {
        return;
    };
    let active = state.my_reaction_names(rp.post_id);
    let count = filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis).len();
    if count == 0 {
        return;
    }
    let next = (rp.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let (Overlay::ReactionPicker(rp), Ok(idx)) = (&mut state.overlay, usize::try_from(next)) {
        rp.selected = idx;
    }
}

pub(super) fn confirm_reaction_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::ReactionPicker(rp) = std::mem::take(&mut state.overlay) else {
        return Vec::new();
    };
    state.sync_composer_focus();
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
    let generation = state.workspace_generation;
    let subdomain = server.name.clone();
    let user_id = me.id;
    if state.has_my_reaction(post_id, &emoji_name) {
        vec![Effect::RemoveReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        }]
    } else {
        vec![Effect::AddReaction {
            generation,
            subdomain,
            user_id,
            post_id,
            emoji_name,
        }]
    }
}
