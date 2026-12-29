//! Schedule modal keyboard/paste handling and `/schedule` slash command.

use kerm_chat_core::{
    messages::normalize_scoped_priority,
    scheduled::{
        ScheduleCommandArg, ScheduleTimeParseError, ScheduledPostEntry,
        parse_schedule_command_arg_now,
    },
};
use kerm_tui::{
    CommonNavAction,
    event::{KeyCode, KeyEvent, Modifiers},
};
use rust_i18n::t;

use super::{
    Effect, PostEffect,
    composer_submit::ComposerTarget,
    params::{CreateScheduledPostParams, UpdateScheduledPostParams},
};
use crate::state::{
    AppState, Overlay, ScheduleModalFocus, ScheduleModalMode, ScheduleModalState, ScheduleSource,
};

/// Opens the schedule modal for the active channel or thread composer (`Alt+S`).
pub(super) fn open_schedule_modal_from_composer(
    state: &mut AppState,
    in_thread: bool,
) -> Vec<Effect> {
    if state.editing_post.is_some() || state.editing_scheduled.is_some() {
        return Vec::new();
    }
    let Some((channel_id, root_id, message, attachments, source)) =
        collect_composer_payload(state, in_thread)
    else {
        return Vec::new();
    };
    if state.is_channel_deactivated_dm(channel_id) {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return Vec::new();
    }
    if message.trim().is_empty() && attachments.is_empty() {
        state.set_info(t!("scheduled.empty_message").into_owned());
        return Vec::new();
    }
    if !super::composer_submit::ensure_post_length_within_limit(state, message.trim()) {
        return Vec::new();
    }
    let priority = normalize_scoped_priority(root_id, state.composer_priority.to_api_priority());
    let modal = ScheduleModalState::open_create(ScheduleModalMode::Create {
        channel_id,
        root_id,
        message,
        attachments,
        priority,
        source,
    });
    state.open_overlay(Overlay::ScheduleModal(Box::new(modal)));
    Vec::new()
}

/// Opens the schedule modal in Reschedule mode for an existing scheduled post.
pub(super) fn open_reschedule_modal(state: &mut AppState, entry: ScheduledPostEntry) {
    let modal = ScheduleModalState::open_reschedule(entry);
    state.open_overlay(Overlay::ScheduleModal(Box::new(modal)));
}

/// Executes `/schedule [when] [message]` from the main channel or thread composer.
pub(super) fn cmd_schedule(
    state: &mut AppState,
    target: ComposerTarget,
    arg: Option<&str>,
) -> Vec<Effect> {
    match parse_schedule_command_arg_now(arg.unwrap_or("")) {
        Ok(ScheduleCommandArg::Empty) => {
            let key = state
                .keymap
                .composer
                .primary_key(crate::keymap::ChatComposerAction::ScheduleMessage);
            let key_label = key.as_deref().unwrap_or("Alt+s");
            state.set_info(t!("scheduled.cmd_usage", key = key_label).into_owned());
            Vec::new()
        }
        Ok(ScheduleCommandArg::TimeOnly { .. }) => {
            state.set_error(t!("scheduled.cmd_missing_message").into_owned());
            Vec::new()
        }
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms,
            message,
        }) => build_slash_schedule_effect(state, target, scheduled_at_ms, message),
        Err(err) => {
            state.set_error(format_parse_error(err));
            Vec::new()
        }
    }
}

fn build_slash_schedule_effect(
    state: &mut AppState,
    target: ComposerTarget,
    scheduled_at_ms: u64,
    message: String,
) -> Vec<Effect> {
    let (Some(subdomain), Some(user_id), Some(channel_id)) = (
        state.active_server().map(|s| s.name.clone()),
        state.me.as_ref().map(|m| m.id),
        target.channel_id(state),
    ) else {
        return Vec::new();
    };
    if state.is_channel_deactivated_dm(channel_id) {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return Vec::new();
    }
    if !super::composer_submit::ensure_post_length_within_limit(state, &message) {
        return Vec::new();
    }
    let attachments = if target.in_thread() {
        state
            .thread
            .as_deref()
            .map_or_default(|t| t.session.pending_attachments.clone())
    } else {
        state.pending_attachments.clone()
    };
    let priority =
        normalize_scoped_priority(target.root_id(), state.composer_priority.to_api_priority());
    vec![Effect::Post(PostEffect::CreateScheduledPost(Box::new(
        CreateScheduledPostParams {
            generation: state.workspace_generation,
            subdomain,
            user_id,
            channel_id,
            root_id: target.root_id(),
            message,
            attachments,
            priority,
            scheduled_at: scheduled_at_ms,
            source: Some(ScheduleSource::SlashCommand),
        },
    )))]
}

/// Handles keyboard input inside `Overlay::ScheduleModal`.
pub(super) fn handle_schedule_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        if let Overlay::ScheduleModal(modal) = &mut state.overlay {
            modal.toggle_focus();
        }
        state.keymap.reset_pending();
        return Vec::new();
    }
    let focus = match &state.overlay {
        Overlay::ScheduleModal(modal) => modal.focus,
        _ => return Vec::new(),
    };
    match focus {
        ScheduleModalFocus::Presets => handle_presets_key(state, key),
        ScheduleModalFocus::CustomInput => handle_custom_input_key(state, key),
    }
}

/// Handles bracketed paste while `Overlay::ScheduleModal` is open.
pub(super) fn paste_schedule_modal_input(state: &mut AppState, text: &str) {
    if let Overlay::ScheduleModal(modal) = &mut state.overlay {
        modal.focus = ScheduleModalFocus::CustomInput;
        kerm_tui::apply_line_paste(&mut modal.custom_input, text, true);
        modal.error = None;
    }
}

fn handle_presets_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        kerm_tui::DispatchOutcome::Matched(CommonNavAction::Confirm) => {
            return confirm_schedule_modal(state);
        }
        kerm_tui::DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            return Vec::new();
        }
        kerm_tui::DispatchOutcome::Matched(nav) => {
            if let Overlay::ScheduleModal(modal) = &mut state.overlay {
                match nav {
                    CommonNavAction::MoveUp => modal.move_preset(-1),
                    CommonNavAction::MoveDown => modal.move_preset(1),
                    CommonNavAction::JumpTop => modal.selected_preset = 0,
                    CommonNavAction::JumpBottom => {
                        modal.selected_preset = modal.presets.len().saturating_sub(1);
                    }
                    _ => {}
                }
            }
            return Vec::new();
        }
        kerm_tui::DispatchOutcome::Pending(_) => return Vec::new(),
        kerm_tui::DispatchOutcome::Unmatched => {}
    }
    if let KeyCode::Char(c) = key.code
        && (key.modifiers == Modifiers::NONE || key.modifiers == Modifiers::SHIFT)
        && (c.is_ascii_digit() || c == '+')
        && let Overlay::ScheduleModal(modal) = &mut state.overlay
    {
        modal.focus = ScheduleModalFocus::CustomInput;
        modal.custom_input.push(c);
        modal.error = None;
    }
    Vec::new()
}

fn handle_custom_input_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match super::overlays::dispatch_text_input_modal_nav(&mut state.keymap.common.nav, key) {
        super::overlays::TextInputModalNav::Confirm => return confirm_schedule_modal(state),
        super::overlays::TextInputModalNav::Cancel => {
            state.dismiss_overlay();
            return Vec::new();
        }
        super::overlays::TextInputModalNav::Pending => return Vec::new(),
        super::overlays::TextInputModalNav::NotMatched => {}
    }
    if let Overlay::ScheduleModal(modal) = &mut state.overlay {
        if key.code == KeyCode::Up && key.modifiers == Modifiers::NONE {
            modal.focus = ScheduleModalFocus::Presets;
            modal.error = None;
            return Vec::new();
        }
        if kerm_tui::apply_line_key(&mut modal.custom_input, key) {
            modal.error = None;
        }
    }
    Vec::new()
}

pub(super) fn confirm_schedule_modal(state: &mut AppState) -> Vec<Effect> {
    let scheduled_at = match &mut state.overlay {
        Overlay::ScheduleModal(modal) => match modal.resolve_timestamp_ms() {
            Ok(ts) => ts,
            Err(err) => {
                modal.error = Some(format_parse_error(err));
                return Vec::new();
            }
        },
        _ => return Vec::new(),
    };
    if let Overlay::ScheduleModal(modal) = &state.overlay
        && let ScheduleModalMode::Create { message, .. } = &modal.mode
    {
        let body = message.clone();
        if !super::composer_submit::ensure_post_length_within_limit(state, body.trim()) {
            state.dismiss_overlay();
            return Vec::new();
        }
    }
    let Overlay::ScheduleModal(modal) = state.take_overlay() else {
        return Vec::new();
    };
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![build_schedule_confirm_effect(
        modal.mode,
        (state.workspace_generation, server.name.clone(), me.id),
        scheduled_at,
    )]
}

fn build_schedule_confirm_effect(
    mode: ScheduleModalMode,
    (generation, subdomain, user_id): (u64, kerm_chat_api::Subdomain, uuid::Uuid),
    scheduled_at: u64,
) -> Effect {
    match mode {
        ScheduleModalMode::Create {
            channel_id,
            root_id,
            message,
            attachments,
            priority,
            source,
        } => Effect::Post(PostEffect::CreateScheduledPost(Box::new(
            CreateScheduledPostParams {
                generation,
                subdomain,
                user_id,
                channel_id,
                root_id,
                message,
                attachments,
                priority,
                scheduled_at,
                source: Some(source),
            },
        ))),
        ScheduleModalMode::Reschedule(entry) => Effect::Post(PostEffect::UpdateScheduledPost(
            Box::new(UpdateScheduledPostParams {
                generation,
                subdomain,
                id: entry.id,
                user_id,
                channel_id: entry.channel_id,
                root_id: entry.root_id,
                message: entry.message,
                file_ids: entry.file_ids,
                props: entry.props,
                priority: entry.priority,
                scheduled_at,
            }),
        )),
    }
}

type ComposerPayload = (
    uuid::Uuid,
    Option<uuid::Uuid>,
    String,
    Vec<kerm_chat_core::attachments::PendingAttachment>,
    ScheduleSource,
);

fn collect_composer_payload(state: &AppState, in_thread: bool) -> Option<ComposerPayload> {
    if in_thread {
        let thread = state.thread.as_deref()?;
        Some((
            thread.session.channel_id,
            Some(thread.session.root_post_id),
            thread.composer.lines().join("\n"),
            thread.session.pending_attachments.clone(),
            ScheduleSource::ThreadComposer,
        ))
    } else {
        let channel_id = state.active_channel_id?;
        Some((
            channel_id,
            None,
            state.composer.lines().join("\n"),
            state.pending_attachments.clone(),
            ScheduleSource::ChannelComposer,
        ))
    }
}

pub(crate) fn format_parse_error(err: ScheduleTimeParseError) -> String {
    let key = match err {
        ScheduleTimeParseError::InvalidFormat => "scheduled.error_invalid_time",
        ScheduleTimeParseError::InThePast => "scheduled.error_in_past",
    };
    t!(key).into_owned()
}
