//! Channel creation (`/channel create`), metadata editing (`/rename`, `/header`, `/purpose`),
//! archiving (`/archive`), restoring (`/unarchive`), and privacy conversion (`/privacy`)
//! commands, lifecycle action definitions, and async result reducers.

mod archive_privacy;
mod convert_gm;
#[cfg(test)]
mod convert_gm_tests;
mod modal;

use kerm_chat_api::models::channel::Channel;
use kerm_chat_core::{
    channel_lifecycle::{
        BrowseChannelFilter, ChannelEditField, build_patch_channel_request, channel_display_name,
    },
    command::ChannelCommand,
};
use rust_i18n::t;
use uuid::Uuid;

use self::modal::format_validation_error;
pub(super) use self::{
    archive_privacy::{
        cmd_archive, cmd_privacy, confirm_channel_lifecycle_modal, open_archive_confirm_for_id,
        open_privacy_confirm_for_id,
    },
    convert_gm::{confirm_convert_gm, open_convert_gm_modal_for_id},
    modal::{
        apply_line_modal_key, apply_line_modal_paste, confirm_channel_edit, confirm_create_channel,
        handle_channel_single_line_modal_key, handle_create_channel_key,
        paste_channel_single_line_modal_input, paste_create_channel_input,
    },
};
use super::{
    Effect, QueryEffect, SessionEffect, browse_channels::open_browse_channels_with,
    composer_submit::ComposerTarget,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEditModalState, Overlay},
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
    Archived {
        generation: u64,
        channel_id: Uuid,
        channel_name: String,
    },
    ArchiveFailed {
        generation: u64,
        message: String,
    },
    Restored {
        generation: u64,
        channel: Box<Channel>,
    },
    RestoreFailed {
        generation: u64,
        message: String,
    },
    PrivacyUpdated {
        generation: u64,
        channel: Box<Channel>,
    },
    PrivacyFailed {
        generation: u64,
        message: String,
        is_quota: bool,
    },
    GroupConverted {
        generation: u64,
        channel: Box<Channel>,
    },
    GroupConvertFailed {
        generation: u64,
        message: String,
        is_quota: bool,
    },
}

/// Executes `/channel <create|privacy|archive|unarchive|convert>`.
pub(super) fn cmd_channel(
    state: &mut AppState,
    target: ComposerTarget,
    cmd: ChannelCommand,
) -> Vec<Effect> {
    match cmd {
        ChannelCommand::Create => {
            state.open_overlay(Overlay::CreateChannel(Box::default()));
            Vec::new()
        }
        ChannelCommand::Privacy => cmd_privacy(state, target),
        ChannelCommand::Archive => cmd_archive(state, target),
        ChannelCommand::Unarchive => {
            open_browse_channels_with(state, BrowseChannelFilter::Archived, None)
        }
        ChannelCommand::Convert(name) => convert_gm::cmd_convert_gm(state, target, name),
        ChannelCommand::Usage => {
            state.set_error(t!("cmd.channel_usage").into_owned());
            Vec::new()
        }
    }
}

/// Opens [`Overlay::ChannelEdit`] for `channel_id` and `field` after checking lifecycle guards.
pub(super) fn open_edit_channel_modal_for_id(
    state: &mut AppState,
    channel_id: Uuid,
    field: ChannelEditField,
) -> Vec<Effect> {
    let Some(channel) = archive_privacy::resolve_manageable_channel(state, channel_id) else {
        return Vec::new();
    };
    let initial = match field {
        ChannelEditField::DisplayName => channel.display_name.clone(),
        ChannelEditField::Header => channel.header.clone().unwrap_or_default(),
        ChannelEditField::Purpose => channel.purpose.clone().unwrap_or_default(),
    };
    let label = channel_display_name(&channel).to_owned();
    state.open_overlay(Overlay::ChannelEdit(Box::new(ChannelEditModalState::open(
        channel.id, label, field, initial,
    ))));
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
    let Some(raw_value) = arg else {
        return open_edit_channel_modal_for_id(state, channel_id, field);
    };
    let Some(channel) = archive_privacy::resolve_manageable_channel(state, channel_id) else {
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
        } => modal::apply_modal_quota_failure(
            state,
            generation,
            message,
            is_quota,
            modal::QuotaModalTarget::CreateChannel,
        ),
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
        ChannelLifecycleAction::GroupConverted {
            generation,
            channel,
        } => convert_gm::apply_group_converted(state, generation, *channel),
        ChannelLifecycleAction::GroupConvertFailed {
            generation,
            message,
            is_quota,
        } => modal::apply_modal_quota_failure(
            state,
            generation,
            message,
            is_quota,
            modal::QuotaModalTarget::ConvertGm,
        ),
        other => archive_privacy::reduce_archive_privacy_lifecycle(state, other),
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
    let safe_name = sanitize_terminal_text(channel_display_name(&channel));
    archive_privacy::activate_channel_with_notice(
        state,
        generation,
        channel,
        t!("channel_create.created_notice", name = safe_name.as_str()).into_owned(),
    )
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

pub(super) fn push_refresh_channels(state: &AppState, generation: u64, effects: &mut Vec<Effect>) {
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
