//! Keyboard, paste, and confirm handlers for [`Overlay::CreateChannel`] and
//! [`Overlay::ChannelEdit`].

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::channel_lifecycle::{
    ChannelValidationError, CreateChannelDraft, build_create_channel_request,
    build_patch_channel_request,
};
use rust_i18n::t;

use super::emit_patch_channel;
use crate::{
    action::{Effect, SessionEffect},
    state::{AppState, CreateChannelField, Overlay},
};

/// Handles keyboard input while [`Overlay::CreateChannel`] is open.
pub(in crate::action) fn handle_create_channel_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    if matches!(&state.overlay, Overlay::CreateChannel(m) if m.submitting) {
        return Vec::new();
    }
    match (key.code, key.modifiers) {
        (KeyCode::Tab, KeyModifiers::NONE) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.focus = modal.focus.next();
            }
            return Vec::new();
        }
        (KeyCode::BackTab, _) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.focus = modal.focus.prev();
            }
            return Vec::new();
        }
        (KeyCode::Enter, KeyModifiers::NONE) => return confirm_create_channel(state),
        _ => {}
    }

    let Overlay::CreateChannel(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.focus == CreateChannelField::Kind {
        if matches!(
            (key.code, key.modifiers),
            (
                KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right,
                KeyModifiers::NONE
            )
        ) {
            modal.toggle_kind();
            modal.error = None;
        }
        return Vec::new();
    }
    if let (Some(buf), error) = modal.focused_text_and_error_mut() {
        apply_line_modal_key(buf, error, key);
    }
    Vec::new()
}

/// Handles bracketed paste while [`Overlay::CreateChannel`] is open.
pub(in crate::action) fn paste_create_channel_input(state: &mut AppState, text: &str) {
    if let Overlay::CreateChannel(modal) = &mut state.overlay
        && !modal.submitting
        && let (Some(buf), error) = modal.focused_text_and_error_mut()
    {
        apply_line_modal_paste(buf, error, text);
    }
}

/// Validates and submits [`Overlay::CreateChannel`].
pub(in crate::action) fn confirm_create_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let (kind, display_name, purpose, header) = match &state.overlay {
        Overlay::CreateChannel(modal) if !modal.submitting => (
            modal.kind,
            modal.display_name.clone(),
            modal.purpose.clone(),
            modal.header.clone(),
        ),
        _ => return Vec::new(),
    };
    let request = match build_create_channel_request(CreateChannelDraft {
        team_id,
        kind,
        display_name: &display_name,
        slug_override: None,
        purpose: &purpose,
        header: &header,
    }) {
        Ok(req) => req,
        Err(err) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.error = Some(format_validation_error(err));
            }
            return Vec::new();
        }
    };
    if let Overlay::CreateChannel(modal) = &mut state.overlay {
        modal.submitting = true;
        modal.error = None;
    }
    vec![Effect::Session(SessionEffect::CreateChannel {
        generation: state.workspace_generation,
        subdomain,
        request: Box::new(request),
    })]
}

/// Handles keyboard input while [`Overlay::ChannelEdit`] is open.
pub(in crate::action) fn handle_channel_edit_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    let Overlay::ChannelEdit(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.submitting {
        return Vec::new();
    }
    if key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE {
        return confirm_channel_edit(state);
    }
    apply_line_modal_key(&mut modal.input, &mut modal.error, key);
    Vec::new()
}

/// Handles bracketed paste while [`Overlay::ChannelEdit`] is open.
pub(in crate::action) fn paste_channel_edit_input(state: &mut AppState, text: &str) {
    let Overlay::ChannelEdit(m) = &mut state.overlay else {
        return;
    };
    if !m.submitting {
        apply_line_modal_paste(&mut m.input, &mut m.error, text);
    }
}

/// Validates and submits [`Overlay::ChannelEdit`].
pub(in crate::action) fn confirm_channel_edit(state: &mut AppState) -> Vec<Effect> {
    let (channel_id, field, raw_value) = match &state.overlay {
        Overlay::ChannelEdit(modal) if !modal.submitting => {
            (modal.channel_id, modal.field, modal.input.clone())
        }
        _ => return Vec::new(),
    };
    let request = match build_patch_channel_request(field, &raw_value) {
        Ok(req) => req,
        Err(err) => {
            if let Overlay::ChannelEdit(modal) = &mut state.overlay {
                modal.error = Some(format_validation_error(err));
            }
            return Vec::new();
        }
    };
    let effects = emit_patch_channel(state, channel_id, field, request);
    if !effects.is_empty()
        && let Overlay::ChannelEdit(modal) = &mut state.overlay
    {
        modal.submitting = true;
        modal.error = None;
    }
    effects
}

pub(in crate::action) fn apply_line_modal_key(
    input: &mut String,
    error: &mut Option<String>,
    key: KeyEvent,
) {
    if kerm_tui::apply_line_key(input, key) {
        *error = None;
    }
}

pub(in crate::action) fn apply_line_modal_paste(
    input: &mut String,
    error: &mut Option<String>,
    text: &str,
) {
    let before = input.len();
    kerm_tui::apply_line_paste(input, text, false);
    if input.len() != before {
        *error = None;
    }
}

/// Maps a locale-agnostic [`ChannelValidationError`] to a localized user-facing string.
pub(super) fn format_validation_error(err: ChannelValidationError) -> String {
    match err {
        ChannelValidationError::EmptyDisplayName => {
            t!("channel_validation.empty_display_name").into_owned()
        }
        ChannelValidationError::DisplayNameTooLong { max } => {
            t!("channel_validation.display_name_too_long", max = max).into_owned()
        }
        ChannelValidationError::EmptySlug => t!("channel_validation.empty_slug").into_owned(),
        ChannelValidationError::SlugTooLong { max } => {
            t!("channel_validation.slug_too_long", max = max).into_owned()
        }
        ChannelValidationError::InvalidSlugChars => {
            t!("channel_validation.invalid_slug_chars").into_owned()
        }
        ChannelValidationError::PurposeTooLong { max } => {
            t!("channel_validation.purpose_too_long", max = max).into_owned()
        }
        ChannelValidationError::HeaderTooLong { max } => {
            t!("channel_validation.header_too_long", max = max).into_owned()
        }
    }
}
