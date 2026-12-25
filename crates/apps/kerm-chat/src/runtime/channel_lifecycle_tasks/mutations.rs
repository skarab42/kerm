//! Asynchronous channel lifecycle mutation task spawners (create, patch, archive, restore,
//! and privacy conversion).

use kerm_chat_core::loader::{
    LoadError, archive_channel, convert_group_message_to_private_channel, create_channel,
    is_quota_or_forbidden_error, patch_channel, restore_channel, update_channel_privacy,
};
use uuid::Uuid;

use super::super::{RuntimeContext, load_error_to_action_with};
use crate::action::{
    Action, ChannelLifecycleAction, SessionEffect, params::ConvertGroupMessageParams,
};

/// Spawns channel lifecycle mutation requests (`POST /channels`, `PUT /patch`, `DELETE`,
/// `POST /restore`, `PUT /privacy`).
pub(in crate::runtime) fn spawn_channel_mutation(ctx: &RuntimeContext, effect: SessionEffect) {
    match effect {
        SessionEffect::CreateChannel { .. } | SessionEffect::PatchChannel { .. } => {
            spawn_create_or_patch(ctx, effect);
        }
        SessionEffect::ArchiveChannel { .. } | SessionEffect::RestoreChannel { .. } => {
            spawn_archive_or_restore(ctx, effect);
        }
        SessionEffect::UpdateChannelPrivacy {
            generation,
            subdomain,
            channel_id,
            target_privacy,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(
                match update_channel_privacy(&api, &subdomain, channel_id, target_privacy).await {
                    Ok(channel) => {
                        Action::ChannelLifecycle(ChannelLifecycleAction::PrivacyUpdated {
                            generation,
                            channel: Box::new(channel),
                        })
                    }
                    Err(err) => map_mutation_err(
                        &err,
                        &env_display,
                        generation,
                        MutationFailureKind::Privacy(is_quota_or_forbidden_error(&err)),
                    ),
                },
            )
        }),
        _ => {}
    }
}

fn spawn_create_or_patch(ctx: &RuntimeContext, effect: SessionEffect) {
    match effect {
        SessionEffect::CreateChannel {
            generation,
            subdomain,
            request,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(match create_channel(&api, &subdomain, &request).await {
                Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::Created {
                    generation,
                    channel: Box::new(channel),
                }),
                Err(err) => map_mutation_err(
                    &err,
                    &env_display,
                    generation,
                    MutationFailureKind::Create(is_quota_or_forbidden_error(&err)),
                ),
            })
        }),
        SessionEffect::PatchChannel {
            generation,
            subdomain,
            channel_id,
            field,
            request,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(
                match patch_channel(&api, &subdomain, channel_id, &request).await {
                    Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::Patched {
                        generation,
                        channel: Box::new(channel),
                        field,
                    }),
                    Err(err) => map_mutation_err(
                        &err,
                        &env_display,
                        generation,
                        MutationFailureKind::Patch(channel_id),
                    ),
                },
            )
        }),
        _ => {}
    }
}

fn spawn_archive_or_restore(ctx: &RuntimeContext, effect: SessionEffect) {
    match effect {
        SessionEffect::ArchiveChannel {
            generation,
            subdomain,
            channel_id,
            channel_name,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(match archive_channel(&api, &subdomain, channel_id).await {
                Ok(()) => Action::ChannelLifecycle(ChannelLifecycleAction::Archived {
                    generation,
                    channel_id,
                    channel_name,
                }),
                Err(err) => {
                    map_mutation_err(&err, &env_display, generation, MutationFailureKind::Archive)
                }
            })
        }),
        SessionEffect::RestoreChannel {
            generation,
            subdomain,
            channel_id,
            channel_name: _,
        } => ctx.spawn_api_action(move |api, env_display| async move {
            Some(match restore_channel(&api, &subdomain, channel_id).await {
                Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::Restored {
                    generation,
                    channel: Box::new(channel),
                }),
                Err(err) => {
                    map_mutation_err(&err, &env_display, generation, MutationFailureKind::Restore)
                }
            })
        }),
        _ => {}
    }
}

/// Spawns `POST /api/v4/channels/:channelId/convert_to_channel?team_id=:teamId`.
pub(in crate::runtime) fn spawn_convert_group_message(
    ctx: &RuntimeContext,
    params: ConvertGroupMessageParams,
) {
    let ConvertGroupMessageParams {
        generation,
        subdomain,
        request,
    } = params;
    ctx.spawn_api_action(move |api, env_display| async move {
        Some(
            match convert_group_message_to_private_channel(&api, &subdomain, &request).await {
                Ok(channel) => Action::ChannelLifecycle(ChannelLifecycleAction::GroupConverted {
                    generation,
                    channel: Box::new(channel),
                }),
                Err(err) => map_mutation_err(
                    &err,
                    &env_display,
                    generation,
                    MutationFailureKind::ConvertGroup(is_quota_or_forbidden_error(&err)),
                ),
            },
        )
    });
}

#[derive(Clone, Copy)]
enum MutationFailureKind {
    Create(bool),
    Patch(Uuid),
    Archive,
    Restore,
    Privacy(bool),
    ConvertGroup(bool),
}

fn map_mutation_err(
    err: &LoadError,
    env_display: &str,
    generation: u64,
    kind: MutationFailureKind,
) -> Action {
    load_error_to_action_with(err, env_display, generation, |message| {
        Action::ChannelLifecycle(match kind {
            MutationFailureKind::Create(is_quota) => ChannelLifecycleAction::CreateFailed {
                generation,
                message,
                is_quota,
            },
            MutationFailureKind::Patch(channel_id) => ChannelLifecycleAction::PatchFailed {
                generation,
                channel_id,
                message,
            },
            MutationFailureKind::Archive => ChannelLifecycleAction::ArchiveFailed {
                generation,
                message,
            },
            MutationFailureKind::Restore => ChannelLifecycleAction::RestoreFailed {
                generation,
                message,
            },
            MutationFailureKind::Privacy(is_quota) => ChannelLifecycleAction::PrivacyFailed {
                generation,
                message,
                is_quota,
            },
            MutationFailureKind::ConvertGroup(is_quota) => {
                ChannelLifecycleAction::GroupConvertFailed {
                    generation,
                    message,
                    is_quota,
                }
            }
        })
    })
}
