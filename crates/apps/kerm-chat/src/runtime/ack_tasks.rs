//! Asynchronous post acknowledgement / unacknowledgement API task spawner.

use kerm_chat_api::ChatClient;
use kerm_chat_core::loader::{acknowledge_post, unacknowledge_post};

use super::{RuntimeContext, unauthorized_action};
use crate::action::{Action, PostAction, params::SetPostAcknowledgementParams};

/// Spawns an API call to acknowledge or unacknowledge a post, reporting
/// [`PostAction::AcknowledgementCompleted`] on completion.
pub(super) fn spawn_set_post_acknowledgement(
    ctx: &RuntimeContext,
    p: SetPostAcknowledgementParams,
) {
    ctx.spawn_api_action(move |api, env| run_post_acknowledgement(api, env, p));
}

async fn run_post_acknowledgement(
    api: ChatClient,
    env_display: String,
    params: SetPostAcknowledgementParams,
) -> Option<Action> {
    let SetPostAcknowledgementParams {
        generation,
        request_id,
        subdomain,
        user_id,
        post_id,
        acknowledged,
    } = params;
    let res = if acknowledged {
        acknowledge_post(&api, &subdomain, user_id, post_id)
            .await
            .map(Some)
    } else {
        unacknowledge_post(&api, &subdomain, user_id, post_id)
            .await
            .map(|()| None)
    };
    let result = match res {
        Ok(ack) => Ok(ack),
        Err(err) => {
            if let Some(auth) = unauthorized_action(&err, &env_display, generation) {
                return Some(auth);
            }
            Err(crate::i18n::format_load_error(&err))
        }
    };
    Some(Action::Post(PostAction::AcknowledgementCompleted {
        generation,
        request_id,
        post_id,
        user_id,
        result,
    }))
}
