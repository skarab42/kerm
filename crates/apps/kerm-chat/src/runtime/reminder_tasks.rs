//! Asynchronous message reminder query and mutation task spawners.

use kerm_chat_core::loader::{LoadError, delete_reminder, load_reminders, set_post_reminder};

use super::{RuntimeContext, unauthorized_action};
use crate::action::{
    Action, PostAction,
    params::{DeleteReminderParams, LoadRemindersParams, SetPostReminderParams},
};

/// Reminder API request dispatched by [`spawn_reminder_task`].
pub(super) enum ReminderTask {
    Load(LoadRemindersParams),
    Set(SetPostReminderParams),
    Delete(DeleteReminderParams),
}

fn finish_reminder_action<T>(
    generation: u64,
    env_display: &str,
    result: Result<T, LoadError>,
    map: impl FnOnce(Result<T, LoadError>) -> PostAction,
) -> Action {
    if let Err(ref err) = result
        && let Some(auth) = unauthorized_action(err, env_display, generation)
    {
        return auth;
    }
    Action::Post(map(result))
}

/// Spawns an async reminder load, set, or delete task, routing `401` to [`WorkspaceAction::AuthFailed`].
pub(super) fn spawn_reminder_task(ctx: &RuntimeContext, task: ReminderTask) {
    ctx.spawn_api_action(move |api, env_display| async move {
        Some(run_reminder_task(&api, &env_display, task).await)
    });
}

async fn run_reminder_task(
    api: &kerm_chat_api::ChatClient,
    env_display: &str,
    task: ReminderTask,
) -> Action {
    match task {
        ReminderTask::Load(p) => {
            let res = load_reminders(api, &p.subdomain, &p.known_user_ids).await;
            finish_reminder_action(p.generation, env_display, res, |result| {
                PostAction::RemindersLoaded {
                    generation: p.generation,
                    result: result.map(Box::new),
                }
            })
        }
        ReminderTask::Set(p) => {
            let res = set_post_reminder(api, &p.subdomain, p.post_id, p.target).await;
            finish_reminder_action(p.generation, env_display, res, |result| {
                PostAction::ReminderSet {
                    generation: p.generation,
                    post_id: p.post_id,
                    target: p.target,
                    result,
                }
            })
        }
        ReminderTask::Delete(p) => {
            let res = delete_reminder(api, &p.subdomain, p.reminder_id).await;
            finish_reminder_action(p.generation, env_display, res, |result| {
                PostAction::ReminderDeleted {
                    generation: p.generation,
                    reminder_id: p.reminder_id,
                    result,
                }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, time::Duration};

    use kerm_chat_api::{Subdomain, Url};
    use kerm_chat_core::config::UserConfig;
    use kerm_tui::{NotifyCapabilities, TuiPreferences};
    use serde_json::json;
    use tokio::{net::TcpListener, sync::mpsc, time::timeout};
    use uuid::Uuid;

    use super::{ReminderTask, spawn_reminder_task};
    use crate::{
        action::{
            Action, WorkspaceAction,
            params::{DeleteReminderParams, LoadRemindersParams},
        },
        runtime::{
            EndpointOverrides, RuntimeContext,
            draft_tests::request as next_request,
            tests::{isolated_config_store, make_api},
        },
    };

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

    async fn assert_401_auth_failed(
        listener: &TcpListener,
        rx: &mut mpsc::Receiver<Action>,
        expected_prefix: &str,
        generation: u64,
    ) -> TestResult {
        let req = next_request(listener).await?;
        assert!(req.line.starts_with(expected_prefix), "got: {}", req.line);
        req.respond("401 Unauthorized", json!({"message": "expired"}))
            .await?;
        let action = timeout(Duration::from_secs(3), rx.recv())
            .await?
            .ok_or("missing action")?;
        assert!(matches!(
            action,
            Action::Workspace(WorkspaceAction::AuthFailed { generation: g, .. }) if g == generation
        ));
        Ok(())
    }

    #[tokio::test]
    async fn load_and_delete_reminders_route_401_to_auth_failed() -> TestResult {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = Url::parse(&format!("http://{}", listener.local_addr()?))?;
        let (_dir, store) = isolated_config_store()?;
        let (tx, mut rx) = mpsc::channel(8);
        let mut ctx = RuntimeContext::new(
            (Some(make_api(base)?), EndpointOverrides::default()),
            store,
            (UserConfig::default(), TuiPreferences::default()),
            tx,
            NotifyCapabilities::detect_from_env(|_| None),
        );
        ctx.fake_io = true;

        let sub = Subdomain::parse("acme")?;
        spawn_reminder_task(
            &ctx,
            ReminderTask::Load(LoadRemindersParams {
                generation: 7,
                subdomain: sub.clone(),
                known_user_ids: HashSet::new(),
            }),
        );
        assert_401_auth_failed(&listener, &mut rx, "GET /api/v4/users/me/reminders ", 7).await?;

        let rem_id = Uuid::from_u128(55);
        spawn_reminder_task(
            &ctx,
            ReminderTask::Delete(DeleteReminderParams {
                generation: 7,
                subdomain: sub,
                reminder_id: rem_id,
            }),
        );
        let prefix = format!("DELETE /api/v4/users/me/reminders/{rem_id} ");
        assert_401_auth_failed(&listener, &mut rx, &prefix, 7).await?;
        Ok(())
    }
}
