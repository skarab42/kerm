//! Composer message priority picker (`Alt+m`) and `/priority` slash-command handlers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::post::PostPriorityLevel;
use kerm_chat_core::messages::{ComposerPriority, PriorityParseError, parse_priority_command_arg};
use kerm_tui::{CommonNavAction, DispatchOutcome};
use rust_i18n::t;

use super::{Effect, composer_submit::ComposerTarget, drafts::sync_channel_draft};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, Overlay, PriorityPickerState},
};

/// Opens [`Overlay::PriorityPicker`] from the main composer (`Alt+m`), or shows a quiet notice
/// when invoked in a thread, preview mode, deactivated DM, or while editing a post.
pub(super) fn open_priority_picker_from_composer(
    state: &mut AppState,
    in_thread: bool,
) -> Vec<Effect> {
    if in_thread {
        state.set_info(t!("priority.thread_unsupported").into_owned());
        return Vec::new();
    }
    if !guard_composer_priority_access(state, ComposerTarget::Channel) {
        return Vec::new();
    }
    state.open_overlay(Overlay::PriorityPicker(PriorityPickerState::open(
        state.composer_priority,
    )));
    Vec::new()
}

/// Executes `/priority [standard|important|urgent] [ack] [persistent]`.
pub(super) fn cmd_priority(
    state: &mut AppState,
    target: ComposerTarget,
    arg: Option<&str>,
) -> Vec<Effect> {
    if target.in_thread() {
        state.set_info(t!("priority.thread_unsupported").into_owned());
        return Vec::new();
    }
    if !guard_composer_priority_access(state, target) {
        return Vec::new();
    }
    let Some(raw) = arg.map(str::trim).filter(|s| !s.is_empty()) else {
        state.open_overlay(Overlay::PriorityPicker(PriorityPickerState::open(
            state.composer_priority,
        )));
        return Vec::new();
    };
    match parse_priority_command_arg(raw) {
        Ok(priority) => {
            state.composer_priority = priority;
            state.set_info(format_priority_applied_notice(priority));
            sync_channel_draft(state)
        }
        Err(err) => {
            state.set_error(format_priority_parse_error(&err));
            Vec::new()
        }
    }
}

/// Handles keyboard input while [`Overlay::PriorityPicker`] is open.
pub(super) fn handle_priority_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let bare = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    if bare && handle_bare_priority_key(state, key.code) {
        return Vec::new();
    }
    let DispatchOutcome::Matched(action) = state.keymap.common.nav.dispatch(key) else {
        return Vec::new();
    };
    match action {
        CommonNavAction::MoveUp => move_priority_picker(state, -1),
        CommonNavAction::MoveDown => move_priority_picker(state, 1),
        CommonNavAction::JumpTop => jump_priority_picker(state, true),
        CommonNavAction::JumpBottom => jump_priority_picker(state, false),
        CommonNavAction::Confirm => return apply_priority_picker(state),
        CommonNavAction::Cancel => state.dismiss_overlay(),
        _ => {}
    }
    Vec::new()
}

fn handle_bare_priority_key(state: &mut AppState, code: KeyCode) -> bool {
    match code {
        KeyCode::Char(' ') => {
            if let Overlay::PriorityPicker(modal) = &mut state.overlay {
                modal.activate_row(modal.selected);
            }
        }
        KeyCode::Char('q') => state.dismiss_overlay(),
        KeyCode::Char('j') => move_priority_picker(state, 1),
        KeyCode::Char('k') => move_priority_picker(state, -1),
        KeyCode::Home => jump_priority_picker(state, true),
        KeyCode::End => jump_priority_picker(state, false),
        _ => return false,
    }
    true
}

const fn jump_priority_picker(state: &mut AppState, top: bool) {
    if let Overlay::PriorityPicker(modal) = &mut state.overlay {
        if top {
            modal.jump_top();
        } else {
            modal.jump_bottom();
        }
    }
}

/// Moves the highlighted row inside [`Overlay::PriorityPicker`].
pub(super) fn move_priority_picker(state: &mut AppState, delta: isize) {
    if let Overlay::PriorityPicker(modal) = &mut state.overlay {
        modal.move_by(delta);
    }
}

/// Selects and activates a row inside [`Overlay::PriorityPicker`] on mouse click.
pub(super) const fn click_priority_picker_row(state: &mut AppState, idx: usize) {
    if let Overlay::PriorityPicker(modal) = &mut state.overlay
        && idx < PriorityPickerState::ROW_COUNT
    {
        modal.selected = idx;
        modal.activate_row(idx);
    }
}

fn apply_priority_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::PriorityPicker(modal) = state.take_overlay() else {
        return Vec::new();
    };
    state.composer_priority = modal.draft;
    state.set_info(format_priority_applied_notice(modal.draft));
    sync_channel_draft(state)
}

fn guard_composer_priority_access(state: &mut AppState, target: ComposerTarget) -> bool {
    if state.is_previewing_channel() {
        state.set_info(t!("priority.preview_unsupported").into_owned());
        return false;
    }
    if state.is_active_channel_deactivated_dm()
        || target
            .channel_id(state)
            .is_some_and(|id| state.is_channel_deactivated_dm(id))
    {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return false;
    }
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        state.set_info(t!("priority.editing_unsupported").into_owned());
        return false;
    }
    true
}

fn format_priority_applied_notice(priority: ComposerPriority) -> String {
    let level_key = match priority.level {
        PostPriorityLevel::Standard => return t!("priority.applied_standard").into_owned(),
        PostPriorityLevel::Important => "priority.level_important",
        PostPriorityLevel::Urgent => "priority.level_urgent",
    };
    let level = t!(level_key);
    let flags = priority_flag_labels(priority);
    if flags.is_empty() {
        t!("priority.applied_level", level = level.as_ref()).into_owned()
    } else {
        t!(
            "priority.applied_level_flags",
            level = level.as_ref(),
            flags = flags.as_str()
        )
        .into_owned()
    }
}

fn priority_flag_labels(priority: ComposerPriority) -> String {
    match (priority.requested_ack, priority.persistent_notifications) {
        (true, true) => format!(
            "{}, {}",
            t!("priority.flag_ack"),
            t!("priority.flag_persistent")
        ),
        (true, false) => t!("priority.flag_ack").into_owned(),
        (false, true) => t!("priority.flag_persistent").into_owned(),
        (false, false) => String::new(),
    }
}

fn format_priority_parse_error(err: &PriorityParseError) -> String {
    match err {
        PriorityParseError::UnknownLevel(raw) if raw.is_empty() => {
            t!("priority.err_usage").into_owned()
        }
        PriorityParseError::UnknownLevel(raw) => {
            let safe = sanitize_terminal_text(raw);
            t!("priority.err_unknown_level", value = safe.as_str()).into_owned()
        }
        PriorityParseError::UnknownFlag(raw) => {
            let safe = sanitize_terminal_text(raw);
            t!("priority.err_unknown_flag", value = safe.as_str()).into_owned()
        }
        PriorityParseError::AckRequiresElevatedPriority => {
            t!("priority.err_ack_requires_elevated").into_owned()
        }
        PriorityParseError::PersistentRequiresUrgent => {
            t!("priority.err_persistent_requires_urgent").into_owned()
        }
    }
}
