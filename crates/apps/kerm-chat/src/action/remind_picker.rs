//! Post reminder picker (`m` on a selected message): keyboard, paste, and async result reducer.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{ReminderPreset, ReminderTarget, models::post::Post};
use kerm_chat_core::{
    attachments::first_post_file,
    loader::{LoadError, LoadErrorKind, LoadErrorReason},
    messages::resolve_author,
    reminders::parse_custom_reminder_secs_now,
};
use kerm_tui::{CommonNavAction, DispatchOutcome, format_inline_text};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, params::SetPostReminderParams, schedule_modal::format_parse_error,
    search::is_blocked_single_line_newline,
};
use crate::{
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    state::{AppState, Overlay, RemindPickerFocus, RemindPickerState},
};

/// Returns the localized display label for a [`ReminderPreset`].
#[must_use]
pub(crate) fn reminder_preset_label(preset: ReminderPreset) -> String {
    t!(match preset {
        ReminderPreset::Minutes30 => "reminders.preset_30m",
        ReminderPreset::Hours1 => "reminders.preset_1h",
        ReminderPreset::Hours2 => "reminders.preset_2h",
        ReminderPreset::Tomorrow => "reminders.preset_tomorrow",
        ReminderPreset::Monday => "reminders.preset_next_monday",
    })
    .into_owned()
}

/// Opens `Overlay::RemindPicker` for the selected post in the channel or thread stream.
///
/// No-op when no post is selected or when the selected post is ephemeral.
pub(super) fn open_remind_picker_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(post) = state.selected_post(in_thread) else {
        return;
    };
    if post.is_ephemeral() {
        state.set_info(t!("messages.ephemeral_action_unsupported").into_owned());
        return;
    }
    let post_id = post.id;
    let preview = build_post_preview(state, post);
    let modal = RemindPickerState::open(post_id, preview, state.reminder_custom_date, &state.theme);
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));
}

/// Formats a sanitized single-line preview of a post's body or attachment summary.
#[must_use]
pub(crate) fn format_post_body_preview(post: &Post) -> String {
    let body_raw = if !post.message.trim().is_empty() {
        post.message.clone()
    } else if let Some(summary) = post.attachment_summary() {
        summary
    } else if let Some(file) = first_post_file(post) {
        file.name.clone()
    } else if !post.file_ids.is_empty() {
        t!("reminders.attachment_fallback").into_owned()
    } else {
        String::new()
    };
    let collapsed = body_raw.split_whitespace().collect::<Vec<_>>().join(" ");
    sanitize_terminal_text(&format_inline_text(&collapsed))
}

fn build_post_preview(state: &AppState, post: &Post) -> String {
    let author_raw = resolve_author(post, state.me.as_ref(), &state.users)
        .name
        .unwrap_or_else(|| t!("messages.unknown_author").into_owned());
    let author = sanitize_terminal_text(&author_raw);
    let body = format_post_body_preview(post);

    if body.is_empty() {
        author
    } else {
        format!("{author}: {body}")
    }
}

/// Handles keyboard input inside `Overlay::RemindPicker`.
pub(super) fn handle_remind_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let (focus, submitting) = match &state.overlay {
        Overlay::RemindPicker(modal) => (modal.focus, modal.submitting),
        _ => return Vec::new(),
    };
    if submitting {
        return Vec::new();
    }
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        let theme = state.theme;
        if let Overlay::RemindPicker(modal) = &mut state.overlay {
            modal.toggle_focus(&theme);
        }
        return Vec::new();
    }
    if key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE {
        return confirm_remind_picker(state);
    }
    match focus {
        RemindPickerFocus::Presets => handle_presets_key(state, key),
        RemindPickerFocus::Custom => handle_custom_input_key(state, key),
    }
}

/// Handles bracketed paste while `Overlay::RemindPicker` is open.
pub(super) fn paste_remind_picker_input(state: &mut AppState, text: &str) {
    let theme = state.theme;
    let Overlay::RemindPicker(modal) = &mut state.overlay else {
        return;
    };
    if !modal.custom_enabled || modal.submitting {
        return;
    }
    let clean = kerm_tui::sanitize_pasted_text(text, false);
    if !clean.is_empty() {
        modal.focus_custom(&theme);
        kerm_tui::apply_composer_paste(&mut modal.custom_input, &clean);
        modal.error = None;
    }
}

/// Handles mouse wheel scrolling inside `Overlay::RemindPicker`.
pub(super) fn scroll_remind_picker(state: &mut AppState, dir: isize) {
    let theme = state.theme;
    if let Overlay::RemindPicker(modal) = &mut state.overlay
        && !modal.submitting
    {
        modal.focus_presets(&theme);
        modal.move_preset(dir);
    }
}

/// Selects preset row `idx` and submits the reminder (used by mouse click).
pub(super) fn click_remind_picker_preset(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let theme = state.theme;
    if let Overlay::RemindPicker(modal) = &mut state.overlay {
        if modal.submitting || idx >= ReminderPreset::ALL.len() {
            return Vec::new();
        }
        modal.focus_presets(&theme);
        modal.selected_preset = idx;
    }
    confirm_remind_picker(state)
}

fn handle_presets_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('q') && key.modifiers == KeyModifiers::NONE {
        state.dismiss_overlay();
        return Vec::new();
    }
    if key.modifiers == KeyModifiers::CONTROL {
        let delta = match key.code {
            KeyCode::Char('p') => Some(-1),
            KeyCode::Char('n') => Some(1),
            _ => None,
        };
        if let Some(d) = delta {
            if let Overlay::RemindPicker(modal) = &mut state.overlay {
                modal.move_preset(d);
            }
            return Vec::new();
        }
    }
    if let DispatchOutcome::Matched(nav) = state.keymap.common.nav.dispatch(key) {
        match nav {
            CommonNavAction::MoveUp => {
                if let Overlay::RemindPicker(modal) = &mut state.overlay {
                    modal.move_preset(-1);
                }
            }
            CommonNavAction::MoveDown => {
                if let Overlay::RemindPicker(modal) = &mut state.overlay {
                    modal.move_preset(1);
                }
            }
            CommonNavAction::Confirm => return confirm_remind_picker(state),
            CommonNavAction::Cancel => state.dismiss_overlay(),
            _ => {}
        }
        return Vec::new();
    }
    if key.modifiers == KeyModifiers::NONE
        && let Some(d) = match key.code {
            KeyCode::Char('k') => Some(-1),
            KeyCode::Char('j') => Some(1),
            _ => None,
        }
        && let Overlay::RemindPicker(modal) = &mut state.overlay
    {
        modal.move_preset(d);
    }
    Vec::new()
}

fn handle_custom_input_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Up && key.modifiers == KeyModifiers::NONE {
        let theme = state.theme;
        if let Overlay::RemindPicker(modal) = &mut state.overlay {
            modal.focus_presets(&theme);
            modal.error = None;
        }
        return Vec::new();
    }
    if is_blocked_single_line_newline(key) {
        return Vec::new();
    }
    if let Overlay::RemindPicker(modal) = &mut state.overlay {
        let before = modal.custom_text().to_owned();
        kerm_tui::apply_composer_key(&mut modal.custom_input, key);
        if modal.custom_text() != before {
            modal.error = None;
        }
    }
    Vec::new()
}

pub(super) fn confirm_remind_picker(state: &mut AppState) -> Vec<Effect> {
    let (post_id, target) = match &mut state.overlay {
        Overlay::RemindPicker(modal) => {
            if modal.submitting {
                return Vec::new();
            }
            let target = match modal.focus {
                RemindPickerFocus::Presets => ReminderTarget::Preset(modal.selected_preset_value()),
                RemindPickerFocus::Custom => {
                    match parse_custom_reminder_secs_now(modal.custom_text()) {
                        Ok(secs) => ReminderTarget::CustomUnixSecs(secs),
                        Err(err) => {
                            modal.error = Some(format_parse_error(err));
                            return Vec::new();
                        }
                    }
                }
            };
            (modal.post_id, target)
        }
        _ => return Vec::new(),
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    if let Overlay::RemindPicker(modal) = &mut state.overlay {
        modal.submitting = true;
        modal.error = None;
    }
    vec![Effect::Post(PostEffect::SetPostReminder(
        SetPostReminderParams {
            generation,
            subdomain,
            post_id,
            target,
        },
    ))]
}

/// Applies the async result of `POST /api/v4/users/me/posts/{post_id}/reminder`.
pub(super) fn handle_post_reminder_set(
    state: &mut AppState,
    generation: u64,
    post_id: Uuid,
    target: ReminderTarget,
    result: Result<(), LoadError>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let modal_matches = matches!(&state.overlay, Overlay::RemindPicker(m) if m.post_id == post_id);
    match result {
        Ok(()) => {
            if modal_matches {
                state.dismiss_overlay();
            }
            let when = format_reminder_target(target);
            state.set_info(t!("reminders.set_success", when = when.as_str()).into_owned());
        }
        Err(err) => {
            if modal_matches {
                if let Some(inline_err) = inline_custom_reminder_error(target, &err) {
                    if let Overlay::RemindPicker(modal) = &mut state.overlay {
                        modal.submitting = false;
                        modal.error = Some(inline_err);
                    }
                    return Vec::new();
                }
                state.dismiss_overlay();
            }
            state.set_error(crate::i18n::format_load_error(&err));
        }
    }
    Vec::new()
}

fn inline_custom_reminder_error(target: ReminderTarget, err: &LoadError) -> Option<String> {
    if !matches!(target, ReminderTarget::CustomUnixSecs(_)) {
        return None;
    }
    if err.kind == LoadErrorKind::Forbidden {
        Some(t!("reminders.error_custom_forbidden").into_owned())
    } else if matches!(err.reason, LoadErrorReason::Unprocessable(_)) {
        Some(t!("reminders.error_custom_invalid").into_owned())
    } else {
        None
    }
}

fn format_reminder_target(target: ReminderTarget) -> String {
    match target {
        ReminderTarget::Preset(preset) => reminder_preset_label(preset),
        ReminderTarget::CustomUnixSecs(secs) => {
            let ms = u64::try_from(secs.saturating_mul(1_000)).unwrap_or(0);
            format_scheduled_timestamp(ms)
        }
    }
}
