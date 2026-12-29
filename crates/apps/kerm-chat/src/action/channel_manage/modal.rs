//! Keyboard, paste, and confirm handlers for [`Overlay::CreateChannel`] and
//! [`Overlay::ChannelEdit`].

use kerm_chat_core::channel_lifecycle::{
    ChannelValidationError, CreateChannelDraft, build_create_channel_request,
    build_patch_channel_request,
};
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome, event::KeyEvent,
};
use rust_i18n::t;

use super::{convert_gm::confirm_convert_gm, emit_patch_channel};
use crate::{
    action::{
        Effect, SessionEffect,
        overlays::{TextInputModalNav, dispatch_text_input_modal_nav},
    },
    state::{AppState, CreateChannelField, Overlay},
};

/// Handles keyboard input while [`Overlay::CreateChannel`] is open.
pub(in crate::action) fn handle_create_channel_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let focus = match &state.overlay {
        Overlay::CreateChannel(m) if !m.submitting => m.focus,
        _ => return Vec::new(),
    };
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.focus = modal.focus.next();
            }
            state.keymap.reset_pending();
            return Vec::new();
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.focus = modal.focus.prev();
            }
            state.keymap.reset_pending();
            return Vec::new();
        }
        _ => {}
    }
    if focus == CreateChannelField::Kind {
        return handle_create_channel_kind_key(state, key);
    }
    match dispatch_text_input_modal_nav(&mut state.keymap.common.nav, key) {
        TextInputModalNav::Confirm => return confirm_create_channel(state),
        TextInputModalNav::Cancel => {
            state.dismiss_overlay();
            return Vec::new();
        }
        TextInputModalNav::Pending => return Vec::new(),
        TextInputModalNav::MoveUp | TextInputModalNav::NotMatched => {}
    }

    let Overlay::CreateChannel(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if let (Some(buf), error) = modal.focused_text_and_error_mut() {
        apply_line_modal_key(buf, error, key);
    }
    Vec::new()
}

fn handle_create_channel_kind_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if !state.keymap.common.nav.is_pending() {
        let modal_was_pending = state.keymap.common.modal.is_pending();
        match state.keymap.common.modal.dispatch(key) {
            DispatchOutcome::Matched(CommonModalAction::Toggle) => {
                if let Overlay::CreateChannel(modal) = &mut state.overlay {
                    modal.toggle_kind();
                    modal.error = None;
                }
                return Vec::new();
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            DispatchOutcome::Unmatched if modal_was_pending => return Vec::new(),
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => confirm_create_channel(state),
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Matched(CommonNavAction::MoveLeft | CommonNavAction::MoveRight) => {
            if let Overlay::CreateChannel(modal) = &mut state.overlay {
                modal.toggle_kind();
                modal.error = None;
            }
            Vec::new()
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {
            Vec::new()
        }
    }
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

fn single_line_modal_fields_mut(
    overlay: &mut Overlay,
) -> Option<(bool, &mut String, &mut Option<String>)> {
    match overlay {
        Overlay::ChannelEdit(m) => Some((m.submitting, &mut m.input, &mut m.error)),
        Overlay::ConvertGm(m) => Some((m.submitting, &mut m.display_name, &mut m.error)),
        _ => None,
    }
}

/// Handles keyboard input while [`Overlay::ChannelEdit`] or [`Overlay::ConvertGm`] is open.
pub(in crate::action) fn handle_channel_single_line_modal_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    let is_convert = matches!(state.overlay, Overlay::ConvertGm(_));
    let submitting = match &state.overlay {
        Overlay::ChannelEdit(m) => m.submitting,
        Overlay::ConvertGm(m) => m.submitting,
        _ => return Vec::new(),
    };
    if submitting {
        return Vec::new();
    }
    match dispatch_text_input_modal_nav(&mut state.keymap.common.nav, key) {
        TextInputModalNav::Confirm => {
            return if is_convert {
                confirm_convert_gm(state)
            } else {
                confirm_channel_edit(state)
            };
        }
        TextInputModalNav::Cancel => {
            state.dismiss_overlay();
            return Vec::new();
        }
        TextInputModalNav::Pending => return Vec::new(),
        TextInputModalNav::MoveUp | TextInputModalNav::NotMatched => {}
    }
    if let Some((_, input, error)) = single_line_modal_fields_mut(&mut state.overlay) {
        apply_line_modal_key(input, error, key);
    }
    Vec::new()
}

/// Handles bracketed paste while [`Overlay::ChannelEdit`] or [`Overlay::ConvertGm`] is open.
pub(in crate::action) fn paste_channel_single_line_modal_input(state: &mut AppState, text: &str) {
    if let Some((submitting, input, error)) = single_line_modal_fields_mut(&mut state.overlay)
        && !submitting
    {
        apply_line_modal_paste(input, error, text);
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

/// Target modal for quota/permission failure routing in [`apply_modal_quota_failure`].
#[derive(Clone, Copy)]
pub(super) enum QuotaModalTarget {
    CreateChannel,
    ConvertGm,
}

/// Reduces [`super::ChannelLifecycleAction::CreateFailed`] and
/// [`super::ChannelLifecycleAction::GroupConvertFailed`], mutating only the matching open modal.
pub(super) fn apply_modal_quota_failure(
    state: &mut AppState,
    generation: u64,
    message: String,
    is_quota: bool,
    target: QuotaModalTarget,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let display = if is_quota {
        match target {
            QuotaModalTarget::CreateChannel => t!("channel_create.quota_or_forbidden").into_owned(),
            QuotaModalTarget::ConvertGm => t!("channel_convert.quota_or_forbidden").into_owned(),
        }
    } else {
        message
    };
    match (target, &mut state.overlay) {
        (QuotaModalTarget::CreateChannel, Overlay::CreateChannel(modal)) => {
            modal.submitting = false;
            modal.error = Some(display);
        }
        (QuotaModalTarget::ConvertGm, Overlay::ConvertGm(modal)) => {
            modal.submitting = false;
            modal.error = Some(display);
        }
        _ => state.set_error(display),
    }
    Vec::new()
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
