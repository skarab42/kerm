//! Async kChat conference API tasks for `/meet`.

use kerm_chat_api::{ChatClient, ConferenceJoin, Subdomain};
use kerm_chat_core::loader::{
    LoadError, LoadErrorReason, cancel_or_decline_conference, clean_https_browser_url,
    create_direct_channel, search_users, start_or_answer_conference,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with};
use crate::action::{Action, MeetAction, MeetEffect, MeetLaunchRequest};

/// Dispatches an async conference API effect (`StartOrJoin`, `StartOrJoinDm`, `Cancel`, `Decline`).
pub(super) fn spawn_meet_effect(ctx: &RuntimeContext, effect: MeetEffect) {
    ctx.spawn_api_action(move |api, env_display| async move {
        execute_meet_api(&api, &env_display, effect).await
    });
}

async fn execute_meet_api(
    api: &ChatClient,
    env_display: &str,
    effect: MeetEffect,
) -> Option<Action> {
    let (generation, result) = match effect {
        MeetEffect::StartOrJoin {
            generation,
            subdomain,
            channel_id,
            subject,
            nick,
            web_only,
        } => (
            generation,
            run_start_or_join(api, (&subdomain, channel_id, web_only), (subject, nick)).await,
        ),
        MeetEffect::StartOrJoinDm {
            generation,
            subdomain,
            team_id,
            my_user_id,
            username,
            nick,
        } => (
            generation,
            run_start_or_join_dm(api, (&subdomain, team_id, my_user_id), (&username, nick)).await,
        ),
        MeetEffect::Cancel {
            generation,
            subdomain,
            channel_id,
        } => (
            generation,
            run_cancel_or_decline(api, &subdomain, channel_id, true).await,
        ),
        MeetEffect::Decline {
            generation,
            subdomain,
            channel_id,
        } => (
            generation,
            run_cancel_or_decline(api, &subdomain, channel_id, false).await,
        ),
        MeetEffect::Launch(_) => return None,
    };

    Some(match result {
        Ok(action) => Action::Meet(stamp_generation(action, generation)),
        Err(err) => load_error_to_action_with(&err, env_display, generation, |message| {
            meet_error_action(generation, message)
        }),
    })
}

const fn meet_error_action(generation: u64, message: String) -> Action {
    Action::Meet(MeetAction::Notice {
        generation,
        is_error: true,
        message,
    })
}

fn stamp_generation(action: MeetAction, generation: u64) -> MeetAction {
    match action {
        MeetAction::Ready { request, .. } => MeetAction::Ready {
            generation,
            request,
        },
        MeetAction::Notice {
            is_error, message, ..
        } => MeetAction::Notice {
            generation,
            is_error,
            message,
        },
        other @ MeetAction::Exited { .. } => other,
    }
}

async fn run_start_or_join(
    api: &ChatClient,
    target: (&Subdomain, Uuid, bool),
    labels: (Option<String>, Option<String>),
) -> Result<MeetAction, LoadError> {
    let (subdomain, channel_id, web_only) = target;
    let (fallback_subject, nick) = labels;
    let channel_str = channel_id.to_string();
    let join = start_or_answer_conference(api, subdomain, &channel_str).await?;
    build_ready_action(join, fallback_subject, nick, web_only)
}

async fn run_start_or_join_dm(
    api: &ChatClient,
    scope: (&Subdomain, Uuid, Uuid),
    who: (&str, Option<String>),
) -> Result<MeetAction, LoadError> {
    let (subdomain, team_id, my_user_id) = scope;
    let (username, nick) = who;
    let users = search_users(api, subdomain, team_id, username).await?;
    let Some(target_user) = users
        .into_iter()
        .find(|u| u.username.eq_ignore_ascii_case(username))
    else {
        return Err(LoadError::other(LoadErrorReason::MeetUserNotFound(
            username.to_owned(),
        )));
    };
    let dm = create_direct_channel(api, subdomain, my_user_id, target_user.id).await?;
    let join = start_or_answer_conference(api, subdomain, &dm.id.to_string()).await?;
    let fallback_subject = Some(format!("@{}", target_user.username));
    build_ready_action(join, fallback_subject, nick, false)
}

fn build_ready_action(
    join: ConferenceJoin,
    fallback_subject: Option<String>,
    nick: Option<String>,
    web_only: bool,
) -> Result<MeetAction, LoadError> {
    let Some(clean_url) = clean_https_browser_url(&join.url) else {
        return Err(LoadError::other(LoadErrorReason::MeetInvalidUrl));
    };
    let subject = if join.name.trim().is_empty() {
        fallback_subject
    } else {
        Some(join.name)
    };
    Ok(MeetAction::Ready {
        generation: 0,
        request: MeetLaunchRequest {
            target: clean_url,
            jwt: (!web_only).then_some(join.jwt),
            subject,
            nick,
            web_only,
        },
    })
}

async fn run_cancel_or_decline(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    cancel: bool,
) -> Result<MeetAction, LoadError> {
    let channel_str = channel_id.to_string();
    let updated = cancel_or_decline_conference(api, subdomain, &channel_str, cancel).await?;
    let message = if !updated {
        t!("meet.no_active_call")
    } else if cancel {
        t!("meet.cancelled")
    } else {
        t!("meet.declined")
    };
    Ok(MeetAction::Notice {
        generation: 0,
        is_error: false,
        message: message.into_owned(),
    })
}
