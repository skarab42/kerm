//! Group message to private channel conversion (`/channel convert [name]`) commands,
//! interactive modal handlers, and async result reducers.

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::CurrentUser,
};
use kerm_chat_core::channel_lifecycle::{build_convert_gm_request, channel_display_name};
use rust_i18n::t;
use uuid::Uuid;

use super::{archive_privacy::activate_channel_with_notice, modal::format_validation_error};
use crate::{
    action::{
        Effect, QueryEffect, composer_submit::ComposerTarget, mute::channel_display_label,
        params::ConvertGroupMessageParams,
    },
    format::sanitize_terminal_text,
    state::{AppState, ConvertGmModalState, Overlay},
};

/// Executes `/channel convert [name]` on the active channel (or open thread's parent channel).
pub(super) fn cmd_convert_gm(
    state: &mut AppState,
    target: ComposerTarget,
    name: Option<String>,
) -> Vec<Effect> {
    let channel_id = target.channel_id(state);
    let Some(channel) = resolve_convertible_gm(state, channel_id) else {
        return Vec::new();
    };
    let Some(raw_name) = name else {
        return open_convert_gm_modal(state, channel.id);
    };
    let Some((subdomain, team_id)) = active_server_target(state) else {
        return Vec::new();
    };
    let request = match build_convert_gm_request(channel.id, team_id, &raw_name) {
        Ok(req) => req,
        Err(err) => {
            state.set_error(format_validation_error(err));
            return Vec::new();
        }
    };
    vec![Effect::Query(QueryEffect::ConvertGroupMessage(
        ConvertGroupMessageParams {
            generation: state.workspace_generation,
            subdomain,
            request,
        },
    ))]
}

/// Opens [`Overlay::ConvertGm`] for `channel_id` after verifying guest and channel-type guards.
pub(in crate::action) fn open_convert_gm_modal_for_id(
    state: &mut AppState,
    channel_id: Uuid,
) -> Vec<Effect> {
    let Some(channel) = resolve_convertible_gm(state, Some(channel_id)) else {
        return Vec::new();
    };
    open_convert_gm_modal(state, channel.id)
}

fn open_convert_gm_modal(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let gm_label = channel_display_label(state, channel_id);
    state.open_overlay(Overlay::ConvertGm(Box::new(ConvertGmModalState::open(
        channel_id, gm_label,
    ))));
    Vec::new()
}

fn resolve_convertible_gm(state: &mut AppState, channel_id: Option<Uuid>) -> Option<Channel> {
    if state.me.as_ref().is_some_and(CurrentUser::is_guest) {
        state.set_error(t!("channel_convert.guest_forbidden").into_owned());
        return None;
    }
    let Some(id) = channel_id else {
        state.set_error(t!("channel_convert.only_group_message").into_owned());
        return None;
    };
    let Some(channel) = state.channels.iter().find(|ch| ch.id == id).cloned() else {
        state.set_error(t!("channel_convert.only_group_message").into_owned());
        return None;
    };
    if channel.kind != ChannelType::Group {
        state.set_error(t!("channel_convert.only_group_message").into_owned());
        return None;
    }
    Some(channel)
}

fn active_server_target(state: &AppState) -> Option<(kerm_chat_api::Subdomain, Uuid)> {
    let server = state.active_server()?;
    Some((server.name.clone(), server.effective_team_id()))
}

/// Validates and submits [`Overlay::ConvertGm`].
pub(in crate::action) fn confirm_convert_gm(state: &mut AppState) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_server_target(state) else {
        return Vec::new();
    };
    let (channel_id, raw_name) = match &state.overlay {
        Overlay::ConvertGm(modal) if !modal.submitting => {
            (modal.channel_id, modal.display_name.clone())
        }
        _ => return Vec::new(),
    };
    let request = match build_convert_gm_request(channel_id, team_id, &raw_name) {
        Ok(req) => req,
        Err(err) => {
            if let Overlay::ConvertGm(modal) = &mut state.overlay {
                modal.error = Some(format_validation_error(err));
            }
            return Vec::new();
        }
    };
    if let Overlay::ConvertGm(modal) = &mut state.overlay {
        modal.submitting = true;
        modal.error = None;
    }
    vec![Effect::Query(QueryEffect::ConvertGroupMessage(
        ConvertGroupMessageParams {
            generation: state.workspace_generation,
            subdomain,
            request,
        },
    ))]
}

/// Reduces [`super::ChannelLifecycleAction::GroupConverted`].
pub(super) fn apply_group_converted(
    state: &mut AppState,
    generation: u64,
    channel: Channel,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if matches!(state.overlay, Overlay::ConvertGm(_)) {
        state.dismiss_overlay();
    }
    state
        .hidden_conversations
        .set_group_channel_hidden(channel.id, false);
    if let Some(existing) = state.channels.iter_mut().find(|ch| ch.id == channel.id) {
        *existing = channel.clone();
    }
    let safe_name = sanitize_terminal_text(channel_display_name(&channel));
    activate_channel_with_notice(
        state,
        generation,
        channel,
        t!(
            "channel_convert.converted_notice",
            name = safe_name.as_str()
        )
        .into_owned(),
    )
}
