//! Channel creation (`/channel create`) and metadata editing (`/rename`, `/header`, `/purpose`)
//! commands, lifecycle action definitions, and async result reducers.

mod modal;

use kerm_chat_api::models::channel::Channel;
use kerm_chat_core::{
    channel_lifecycle::{
        ChannelEditField, ChannelValidationError, build_patch_channel_request,
        channel_display_name, is_lifecycle_manageable_channel,
    },
    command::ChannelCommand,
};
use rust_i18n::t;
use uuid::Uuid;

pub(super) use self::modal::{
    apply_line_modal_key, apply_line_modal_paste, confirm_channel_edit, confirm_create_channel,
    handle_channel_edit_key, handle_create_channel_key, paste_channel_edit_input,
    paste_create_channel_input,
};
use super::{
    Effect, QueryEffect, SessionEffect, composer_submit::ComposerTarget,
    workspace::open_channel_by_id,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEditModalState, FocusPane, Overlay},
};

/// Channel browse, Quick Switcher public channel discovery, join, create, and patch results.
#[derive(Debug)]
pub(crate) enum ChannelLifecycleAction {
    BrowseLoaded {
        generation: u64,
        search_gen: u64,
        channels: Vec<Channel>,
    },
    BrowseFailed {
        generation: u64,
        search_gen: u64,
        message: String,
    },
    SwitcherChannelsLoaded {
        generation: u64,
        search_gen: u64,
        channels: Vec<Channel>,
    },
    SwitcherChannelsFailed {
        generation: u64,
        search_gen: u64,
    },
    Joined {
        generation: u64,
        channel: Box<Channel>,
        open_after_join: bool,
    },
    /// `(generation, channel_id, localized_error_message)`.
    JoinFailed(u64, Uuid, String),
    Created {
        generation: u64,
        channel: Box<Channel>,
    },
    CreateFailed {
        generation: u64,
        message: String,
        is_quota: bool,
    },
    Patched {
        generation: u64,
        channel: Box<Channel>,
        field: ChannelEditField,
    },
    PatchFailed {
        generation: u64,
        channel_id: Uuid,
        message: String,
    },
}

/// Executes `/channel <create>`.
pub(super) fn cmd_channel(state: &mut AppState, cmd: ChannelCommand) -> Vec<Effect> {
    match cmd {
        ChannelCommand::Create => {
            state.open_overlay(Overlay::CreateChannel(Box::default()));
        }
        ChannelCommand::Usage => {
            state.set_error(t!("cmd.channel_usage").into_owned());
        }
    }
    Vec::new()
}

/// Executes `/rename [name]`, `/header [text]`, or `/purpose [text]`.
pub(super) fn cmd_edit_channel_field(
    state: &mut AppState,
    target: ComposerTarget,
    field: ChannelEditField,
    arg: Option<String>,
) -> Vec<Effect> {
    let Some(channel_id) = target.channel_id(state) else {
        state.set_error(t!("channel_edit.no_active_channel").into_owned());
        return Vec::new();
    };
    if state.is_channel_previewed(channel_id) {
        state.set_error(t!("channel_edit.preview_not_allowed").into_owned());
        return Vec::new();
    }
    let Some(channel) = state
        .channels
        .iter()
        .find(|ch| ch.id == channel_id)
        .cloned()
    else {
        state.set_error(t!("channel_edit.no_active_channel").into_owned());
        return Vec::new();
    };
    if !is_lifecycle_manageable_channel(channel.kind) {
        state.set_error(t!("channel_edit.dm_not_allowed").into_owned());
        return Vec::new();
    }

    let Some(raw_value) = arg else {
        let initial = match field {
            ChannelEditField::DisplayName => channel.display_name.clone(),
            ChannelEditField::Header => channel.header.clone().unwrap_or_default(),
            ChannelEditField::Purpose => channel.purpose.clone().unwrap_or_default(),
        };
        let label = channel_display_name(&channel).to_owned();
        state.open_overlay(Overlay::ChannelEdit(Box::new(ChannelEditModalState::open(
            channel.id, label, field, initial,
        ))));
        return Vec::new();
    };

    let request = match build_patch_channel_request(field, &raw_value) {
        Ok(req) => req,
        Err(err) => {
            state.set_error(format_validation_error(err));
            return Vec::new();
        }
    };
    emit_patch_channel(state, channel.id, field, request)
}

/// Dispatches `Created`, `CreateFailed`, `Patched`, and `PatchFailed` lifecycle actions.
pub(super) fn reduce_channel_manage_lifecycle(
    state: &mut AppState,
    action: ChannelLifecycleAction,
) -> Vec<Effect> {
    match action {
        ChannelLifecycleAction::Created {
            generation,
            channel,
        } => apply_channel_created(state, generation, *channel),
        ChannelLifecycleAction::CreateFailed {
            generation,
            message,
            is_quota,
        } => apply_channel_create_failed(state, generation, message, is_quota),
        ChannelLifecycleAction::Patched {
            generation,
            channel,
            field,
        } => apply_channel_patched(state, generation, &channel, field),
        ChannelLifecycleAction::PatchFailed {
            generation,
            channel_id,
            message,
        } => apply_channel_patch_failed(state, generation, channel_id, message),
        _ => Vec::new(),
    }
}

/// Reduces [`ChannelLifecycleAction::Created`].
fn apply_channel_created(state: &mut AppState, generation: u64, channel: Channel) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if matches!(state.overlay, Overlay::CreateChannel(_)) {
        state.dismiss_overlay();
    }
    let channel_id = channel.id;
    let safe_name = sanitize_terminal_text(channel_display_name(&channel));

    state.preview_channel = None;
    state.preview_return_channel_id = None;
    state.joining_channel_id = None;
    state.suppress_channel_read_receipt = false;
    state.ensure_channel_entry(channel);

    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    let mut effects = open_channel_by_id(state, channel_id);
    push_refresh_channels(state, generation, &mut effects);
    state.set_info(t!("channel_create.created_notice", name = safe_name.as_str()).into_owned());
    effects
}

/// Reduces [`ChannelLifecycleAction::CreateFailed`].
fn apply_channel_create_failed(
    state: &mut AppState,
    generation: u64,
    message: String,
    is_quota: bool,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let display = if is_quota {
        t!("channel_create.quota_or_forbidden").into_owned()
    } else {
        message
    };
    if let Overlay::CreateChannel(modal) = &mut state.overlay {
        modal.submitting = false;
        modal.error = Some(display);
    } else {
        state.set_error(display);
    }
    Vec::new()
}

/// Reduces [`ChannelLifecycleAction::Patched`].
fn apply_channel_patched(
    state: &mut AppState,
    generation: u64,
    channel: &Channel,
    field: ChannelEditField,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if matches!(&state.overlay, Overlay::ChannelEdit(m) if m.channel_id == channel.id) {
        state.dismiss_overlay();
    }
    let safe_name = sanitize_terminal_text(channel_display_name(channel));
    state.apply_channel_metadata_update(channel);

    let notice = match field {
        ChannelEditField::DisplayName => {
            t!("channel_edit.renamed_notice", name = safe_name.as_str()).into_owned()
        }
        ChannelEditField::Header => t!("channel_edit.header_updated").into_owned(),
        ChannelEditField::Purpose => t!("channel_edit.purpose_updated").into_owned(),
    };
    state.set_info(notice);

    let mut effects = Vec::new();
    push_refresh_channels(state, generation, &mut effects);
    effects
}

fn push_refresh_channels(state: &AppState, generation: u64, effects: &mut Vec<Effect>) {
    if let Some(server) = state.active_server() {
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
        }));
    }
}

/// Reduces [`ChannelLifecycleAction::PatchFailed`].
fn apply_channel_patch_failed(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    message: String,
) -> Vec<Effect> {
    if generation == state.workspace_generation {
        match &mut state.overlay {
            Overlay::ChannelEdit(modal) if modal.channel_id == channel_id => {
                modal.submitting = false;
                modal.error = Some(message);
            }
            _ => state.set_error(message),
        }
    }
    Vec::new()
}

fn emit_patch_channel(
    state: &AppState,
    channel_id: Uuid,
    field: ChannelEditField,
    request: kerm_chat_api::models::channel::PatchChannelRequest,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Session(SessionEffect::PatchChannel {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        channel_id,
        field,
        request: Box::new(request),
    })]
}

/// Maps a locale-agnostic [`ChannelValidationError`] to a localized user-facing string.
fn format_validation_error(err: ChannelValidationError) -> String {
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
