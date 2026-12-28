//! Forward Post submission validation, destination resolution, and async result reduction.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::{
    PostLengthStatus,
    forward::{
        ForwardPrivacy, ForwardTarget, build_forwarded_message, check_forwarded_message_length,
        filtered_forward_targets,
    },
    loader::{ForwardPostDestination, ForwardedPostOutcome},
};
use rust_i18n::t;

use crate::{
    action::{Effect, PostEffect, QueryEffect, params::ForwardPostParams},
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, Overlay},
};

/// Validates and dispatches `PostEffect::ForwardPost` for the active modal.
pub(in crate::action) fn submit_forward_post(state: &mut AppState) -> Vec<Effect> {
    let params = match build_forward_post_params(state) {
        Ok(Some(params)) => params,
        Ok(None) => return Vec::new(),
        Err(err_msg) => {
            if let Overlay::ForwardPost(modal) = &mut state.overlay {
                modal.error = Some(err_msg);
            }
            return Vec::new();
        }
    };
    if let Overlay::ForwardPost(modal) = &mut state.overlay {
        modal.submitting = true;
        modal.error = None;
    }
    vec![Effect::Post(PostEffect::ForwardPost(params))]
}

fn build_forward_post_params(state: &AppState) -> Result<Option<ForwardPostParams>, String> {
    let Overlay::ForwardPost(modal) = &state.overlay else {
        return Ok(None);
    };
    if modal.submitting {
        return Ok(None);
    }
    let Some((destination, target_label)) =
        resolve_forward_destination(state, &modal.privacy, &modal.query, modal.selected)
    else {
        return Err(t!("forward.no_target").into_owned());
    };
    let comment_text = modal.comment_text();
    if let PostLengthStatus::Exceeded {
        current,
        max,
        over_by,
    } = check_forwarded_message_length(&comment_text, &modal.permalink, state.max_post_size)
    {
        return Err(t!(
            "composer.length_exceeded_error",
            current = current,
            max = max,
            over_by = over_by
        )
        .into_owned());
    }
    let Some(server) = state.active_server() else {
        return Ok(None);
    };
    Ok(Some(ForwardPostParams {
        generation: state.workspace_generation,
        request_id: modal.request_id,
        subdomain: server.name.clone(),
        destination,
        target_label,
        message: build_forwarded_message(&comment_text, &modal.permalink),
    }))
}

fn resolve_forward_destination(
    state: &AppState,
    privacy: &ForwardPrivacy,
    query: &str,
    selected: usize,
) -> Option<(ForwardPostDestination, String)> {
    match privacy {
        ForwardPrivacy::PrivateChannel {
            channel_id,
            channel_name,
        } => {
            let label = format!("🔒 {}", sanitize_terminal_text(channel_name));
            Some((ForwardPostDestination::Channel(*channel_id), label))
        }
        ForwardPrivacy::Public => {
            let me_id = state.me.as_ref().map(|m| m.id);
            let targets = filtered_forward_targets(
                privacy,
                &state.channel_entries,
                &state.users,
                me_id,
                query,
            );
            let target = targets.get(selected.min(targets.len().saturating_sub(1)))?;
            match target {
                ForwardTarget::ExistingChannel(entry) => Some((
                    ForwardPostDestination::Channel(entry.channel.id),
                    format_channel_target_label(state, entry),
                )),
                ForwardTarget::NewDm(user) => {
                    let me_id = me_id?;
                    let label = format!("@{}", sanitize_terminal_text(&user.username));
                    Some((
                        ForwardPostDestination::NewDm {
                            me_id,
                            peer_id: user.id,
                        },
                        label,
                    ))
                }
            }
        }
    }
}

fn format_channel_target_label(state: &AppState, entry: &ChannelEntry) -> String {
    let label = sanitize_terminal_text(&state.format_channel_label(entry));
    match entry.channel.kind {
        ChannelType::Public => format!("#{label}"),
        ChannelType::Private => format!("🔒 {label}"),
        ChannelType::Direct => {
            if label.starts_with('@') {
                label
            } else {
                format!("@{label}")
            }
        }
        ChannelType::Group => label,
    }
}

/// Reduces `PostAction::Forwarded` and `PostAction::ForwardFailed` results.
pub(in crate::action) fn reduce_forward_action(
    state: &mut AppState,
    action: crate::action::PostAction,
) -> Vec<Effect> {
    match action {
        crate::action::PostAction::Forwarded {
            generation,
            request_id,
            target_label,
            outcome,
        } if generation == state.workspace_generation => {
            apply_forwarded_outcome(state, generation, request_id, &target_label, *outcome)
        }
        crate::action::PostAction::ForwardFailed {
            generation,
            request_id,
            message,
        } if generation == state.workspace_generation => {
            if let Overlay::ForwardPost(modal) = &mut state.overlay
                && modal.request_id == request_id
            {
                modal.submitting = false;
                modal.error = Some(message);
            } else {
                state.set_error(message);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_forwarded_outcome(
    state: &mut AppState,
    generation: u64,
    request_id: u64,
    target_label: &str,
    outcome: ForwardedPostOutcome,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let Some(dm) = outcome.created_dm {
        state.ensure_channel_entry(dm);
        if let Some(server) = state.active_server() {
            effects.push(Effect::Query(QueryEffect::RefreshChannels {
                generation,
                subdomain: server.name.clone(),
                team_id: server.effective_team_id(),
            }));
        }
    }
    if state.active_channel_id == Some(outcome.post.channel_id) && !state.is_previewing_channel() {
        state.upsert_post(outcome.post);
    }
    if matches!(&state.overlay, Overlay::ForwardPost(modal) if modal.request_id == request_id) {
        state.dismiss_overlay();
    }
    state.set_info(t!("forward.forwarded_notice", target = target_label).into_owned());
    effects
}
