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

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use kerm_chat_api::{BearerToken, ChatClient, ConferenceJoin, HostResolver, Subdomain, Url};
    use kerm_chat_core::loader::LoadErrorReason;
    use uuid::Uuid;

    use super::{build_ready_action, execute_meet_api};
    use crate::action::{Action, MeetAction, MeetEffect};

    fn sample_join(url: &str) -> Result<ConferenceJoin, Box<dyn std::error::Error>> {
        Ok(ConferenceJoin {
            id: "call-1".to_owned(),
            channel_id: Uuid::from_u128(1).to_string(),
            url: url.to_owned(),
            jwt: BearerToken::parse("secret-meet-jwt")?,
            name: "Standup".to_owned(),
        })
    }

    fn http_json(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn spawn_conference_api(
        responses: Vec<String>,
    ) -> Result<ChatClient, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        thread::spawn(move || {
            for resp in responses {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0_u8; 4096];
                    drop(stream.read(&mut buf));
                    drop(stream.write_all(resp.as_bytes()));
                    drop(stream.flush());
                }
            }
        });
        let base = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_meet_tasks_test_token")?;
        Ok(ChatClient::with_resolver(
            &token,
            HostResolver::with_overrides(base.clone(), base),
        )?)
    }

    #[test]
    fn build_ready_action_suppresses_jwt_for_web_only_and_rejects_non_https_url()
    -> Result<(), Box<dyn std::error::Error>> {
        let web = build_ready_action(
            sample_join("https://kmeet.infomaniak.com/room-1?jwt=leak")?,
            Some("#fallback".to_owned()),
            Some("Alice".to_owned()),
            true,
        )?;
        assert!(matches!(
            web,
            MeetAction::Ready { ref request, .. }
                if request.web_only
                    && request.jwt.is_none()
                    && request.target == "https://kmeet.infomaniak.com/room-1"
                    && request.subject.as_deref() == Some("Standup")
        ));

        let native = build_ready_action(
            sample_join("https://kmeet.infomaniak.com/room-1")?,
            Some("#fallback".to_owned()),
            Some("Alice".to_owned()),
            false,
        )?;
        assert!(matches!(
            native,
            MeetAction::Ready { ref request, .. }
                if !request.web_only
                    && request
                        .jwt
                        .as_ref()
                        .is_some_and(|t| t.expose_secret() == "secret-meet-jwt")
        ));

        let invalid = build_ready_action(
            sample_join("http://kmeet.infomaniak.com/room-1")?,
            None,
            None,
            false,
        );
        assert_eq!(
            invalid.err().map(|e| e.reason),
            Some(LoadErrorReason::MeetInvalidUrl)
        );
        Ok(())
    }

    fn start_or_join_effect(
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        web_only: bool,
    ) -> MeetEffect {
        MeetEffect::StartOrJoin {
            generation,
            subdomain,
            channel_id,
            subject: Some("#ops".to_owned()),
            nick: Some("Alice".to_owned()),
            web_only,
        }
    }

    #[tokio::test]
    async fn execute_meet_api_respects_web_only_jwt_suppression_and_invalid_url_error()
    -> Result<(), Box<dyn std::error::Error>> {
        let sub = Subdomain::parse("acme")?;
        let ch_id = Uuid::from_u128(99);
        let ok_join = format!(
            r#"{{"id":"c1","channel_id":"{ch_id}","url":"https://kmeet.infomaniak.com/room-ok?token=strip","jwt":"ephemeral-jwt","name":"Ops"}}"#
        );

        let api_web = spawn_conference_api(vec![http_json("[]"), http_json(&ok_join)])?;
        let web_action = execute_meet_api(
            &api_web,
            ".env",
            start_or_join_effect(7, sub.clone(), ch_id, true),
        )
        .await;
        assert!(matches!(
            web_action,
            Some(Action::Meet(MeetAction::Ready { generation: 7, ref request }))
                if request.web_only
                    && request.jwt.is_none()
                    && request.target == "https://kmeet.infomaniak.com/room-ok"
        ));

        let api_native = spawn_conference_api(vec![http_json("[]"), http_json(&ok_join)])?;
        let native_action = execute_meet_api(
            &api_native,
            ".env",
            start_or_join_effect(8, sub.clone(), ch_id, false),
        )
        .await;
        assert!(matches!(
            native_action,
            Some(Action::Meet(MeetAction::Ready { generation: 8, ref request }))
                if !request.web_only && request.jwt.is_some()
        ));

        let bad_join = format!(
            r#"{{"id":"c2","channel_id":"{ch_id}","url":"http://kmeet.infomaniak.com/insecure","jwt":"ephemeral-jwt","name":"Ops"}}"#
        );
        let api_bad = spawn_conference_api(vec![http_json("[]"), http_json(&bad_join)])?;
        let bad_action =
            execute_meet_api(&api_bad, ".env", start_or_join_effect(9, sub, ch_id, false)).await;
        assert!(matches!(
            bad_action,
            Some(Action::Meet(MeetAction::Notice {
                generation: 9,
                is_error: true,
                ..
            }))
        ));
        Ok(())
    }
}
