//! Channel archive (`/archive`), restore (`/unarchive`), and public ↔ private conversion
//! (`/privacy`) commands, confirmation modals, and async result reducers.

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_chat_core::channel_lifecycle::{
    channel_display_name, is_lifecycle_manageable_channel, toggled_channel_privacy,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{ChannelLifecycleAction, push_refresh_channels};
use crate::{
    action::{
        Effect, SessionEffect, composer_submit::ComposerTarget, workspace::open_channel_by_id,
    },
    format::sanitize_terminal_text,
    state::{AppState, ChannelArchiveConfirmState, ChannelPrivacyConfirmState, FocusPane, Overlay},
};

/// Resolves a joined, non-previewed, lifecycle-manageable (public or private) channel by ID.
///
/// Sets a localized error banner and returns `None` when the channel is missing, currently in
/// read-only preview mode, or a DM/GM channel.
pub(super) fn resolve_manageable_channel(
    state: &mut AppState,
    channel_id: Uuid,
) -> Option<Channel> {
    if state.is_channel_previewed(channel_id) {
        state.set_error(t!("channel_edit.preview_not_allowed").into_owned());
        return None;
    }
    let Some(channel) = state
        .channels
        .iter()
        .find(|ch| ch.id == channel_id)
        .cloned()
    else {
        state.set_error(t!("channel_edit.no_active_channel").into_owned());
        return None;
    };
    if !is_lifecycle_manageable_channel(channel.kind) {
        state.set_error(t!("channel_edit.dm_not_allowed").into_owned());
        return None;
    }
    Some(channel)
}

fn open_confirm_for_target(
    state: &mut AppState,
    target: ComposerTarget,
    open: fn(&mut AppState, Uuid) -> Vec<Effect>,
) -> Vec<Effect> {
    let Some(channel_id) = target.channel_id(state) else {
        state.set_error(t!("channel_edit.no_active_channel").into_owned());
        return Vec::new();
    };
    open(state, channel_id)
}

/// Executes `/archive` or `/channel archive` on the active channel.
pub(in crate::action) fn cmd_archive(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    open_confirm_for_target(state, target, open_archive_confirm_for_id)
}

/// Opens [`Overlay::ChannelArchiveConfirm`] for `channel_id` after verifying lifecycle guards.
pub(in crate::action) fn open_archive_confirm_for_id(
    state: &mut AppState,
    channel_id: Uuid,
) -> Vec<Effect> {
    let Some(channel) = resolve_manageable_channel(state, channel_id) else {
        return Vec::new();
    };
    let channel_label = channel_display_name(&channel).to_owned();
    state.open_overlay(Overlay::ChannelArchiveConfirm(Box::new(
        ChannelArchiveConfirmState {
            channel_id: channel.id,
            channel_label,
        },
    )));
    Vec::new()
}

/// Executes `/privacy` or `/channel privacy` on the active channel.
pub(in crate::action) fn cmd_privacy(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    open_confirm_for_target(state, target, open_privacy_confirm_for_id)
}

/// Opens [`Overlay::ChannelPrivacyConfirm`] for `channel_id` after verifying lifecycle guards.
pub(in crate::action) fn open_privacy_confirm_for_id(
    state: &mut AppState,
    channel_id: Uuid,
) -> Vec<Effect> {
    let Some(channel) = resolve_manageable_channel(state, channel_id) else {
        return Vec::new();
    };
    let Some(target_privacy) = toggled_channel_privacy(channel.kind) else {
        state.set_error(t!("channel_edit.dm_not_allowed").into_owned());
        return Vec::new();
    };
    let channel_label = channel_display_name(&channel).to_owned();
    state.open_overlay(Overlay::ChannelPrivacyConfirm(Box::new(
        ChannelPrivacyConfirmState {
            channel_id: channel.id,
            channel_label,
            target_privacy,
        },
    )));
    Vec::new()
}

/// Confirms [`Overlay::ChannelArchiveConfirm`] or [`Overlay::ChannelPrivacyConfirm`] and
/// dispatches its corresponding [`SessionEffect`].
pub(in crate::action) fn confirm_channel_lifecycle_modal(state: &mut AppState) -> Vec<Effect> {
    let overlay = state.take_overlay();
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let subdomain = server.name.clone();
    let effect = match overlay {
        Overlay::ChannelArchiveConfirm(c) => SessionEffect::ArchiveChannel {
            generation,
            subdomain,
            channel_id: c.channel_id,
            channel_name: c.channel_label,
        },
        Overlay::ChannelPrivacyConfirm(c) => SessionEffect::UpdateChannelPrivacy {
            generation,
            subdomain,
            channel_id: c.channel_id,
            target_privacy: c.target_privacy,
        },
        _ => return Vec::new(),
    };
    vec![Effect::Session(effect)]
}

/// Reduces `Archived`, `ArchiveFailed`, `Restored`, `RestoreFailed`, `PrivacyUpdated`, and
/// `PrivacyFailed` lifecycle actions.
pub(super) fn reduce_archive_privacy_lifecycle(
    state: &mut AppState,
    action: ChannelLifecycleAction,
) -> Vec<Effect> {
    match action {
        ChannelLifecycleAction::Archived {
            generation,
            channel_id,
            channel_name,
        } => apply_channel_archived(state, generation, channel_id, &channel_name),
        ChannelLifecycleAction::ArchiveFailed {
            generation,
            message,
        }
        | ChannelLifecycleAction::RestoreFailed {
            generation,
            message,
        } => {
            if generation == state.workspace_generation {
                state.set_error(message);
            }
            Vec::new()
        }
        ChannelLifecycleAction::Restored {
            generation,
            channel,
        } => apply_channel_restored(state, generation, *channel),
        ChannelLifecycleAction::PrivacyUpdated {
            generation,
            channel,
        } => apply_channel_privacy_updated(state, generation, &channel),
        ChannelLifecycleAction::PrivacyFailed {
            generation,
            message,
            is_quota,
        } => {
            if generation == state.workspace_generation {
                let display = if is_quota {
                    t!("channel_privacy.quota_or_forbidden").into_owned()
                } else {
                    message
                };
                state.set_error(display);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_channel_archived(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    channel_name: &str,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.channels.retain(|ch| ch.id != channel_id);
    state.members.remove(&channel_id);
    state.channel_member_counts.remove(&channel_id);
    state.rebuild_sidebar();

    if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.channel_id == channel_id)
    {
        state.thread = None;
        if matches!(
            state.focus,
            FocusPane::ThreadMessages | FocusPane::ThreadComposer
        ) {
            state.focus = FocusPane::Composer;
        }
    }

    let mut effects = Vec::new();
    if state.active_channel_id == Some(channel_id) {
        if let Some(fallback_id) = state.channel_entries.first().map(|e| e.channel.id) {
            effects.extend(open_channel_by_id(state, fallback_id));
        } else {
            state.active_channel_id = None;
            state.reset_active_channel_state();
            state.sync_composer_placeholder();
            state.sync_composer_focus();
        }
    }

    let safe_name = sanitize_terminal_text(channel_name);
    state.set_info(t!("channel_archive.archived_notice", name = safe_name.as_str()).into_owned());
    push_refresh_channels(state, generation, &mut effects);
    effects
}

/// Clears preview mode, inserts `channel` into the sidebar, focuses the composer, opens &
/// watches `channel`, emits `RefreshChannels`, and shows `notice`.
pub(super) fn activate_channel_with_notice(
    state: &mut AppState,
    generation: u64,
    channel: Channel,
    notice: String,
) -> Vec<Effect> {
    let channel_id = channel.id;
    state.preview_channel = None;
    state.preview_return_channel_id = None;
    state.joining_channel_id = None;
    state.suppress_channel_read_receipt = false;
    state.ensure_channel_entry(channel);

    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    let mut effects = open_channel_by_id(state, channel_id);
    push_refresh_channels(state, generation, &mut effects);
    state.set_info(notice);
    effects
}

fn apply_channel_restored(state: &mut AppState, generation: u64, channel: Channel) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let safe_name = sanitize_terminal_text(channel_display_name(&channel));
    activate_channel_with_notice(
        state,
        generation,
        channel,
        t!("channel_restore.restored_notice", name = safe_name.as_str()).into_owned(),
    )
}

fn apply_channel_privacy_updated(
    state: &mut AppState,
    generation: u64,
    channel: &Channel,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let safe_name = sanitize_terminal_text(channel_display_name(channel));
    state.apply_channel_metadata_update(channel);

    let notice = match channel.kind {
        ChannelType::Private => t!(
            "channel_privacy.converted_to_private",
            name = safe_name.as_str()
        )
        .into_owned(),
        _ => t!(
            "channel_privacy.converted_to_public",
            name = safe_name.as_str()
        )
        .into_owned(),
    };
    state.set_info(notice);

    let mut effects = Vec::new();
    push_refresh_channels(state, generation, &mut effects);
    effects
}
