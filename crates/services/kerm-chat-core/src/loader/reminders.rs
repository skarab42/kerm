//! Asynchronous kChat message reminder loaders and mutation helpers.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
    sync::Arc,
};

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{reminder::ReminderTarget, user::User},
};
use tokio::{sync::Semaphore, task::JoinSet};
use tracing::debug;
use uuid::Uuid;

use super::{LoadError, errors::call_api};
use crate::reminders::{ReminderEntry, sort_reminders};

/// Maximum concurrent `GET /api/v4/posts/{post_id}` requests when hydrating reminders.
const MAX_CONCURRENT_POST_FETCHES: usize = 8;

/// Loaded reminders list together with newly resolved post authors.
#[derive(Debug, Clone)]
pub struct LoadedReminders {
    /// Active reminders sorted ascending by planned delivery time.
    pub entries: Vec<ReminderEntry>,
    /// User profiles fetched for post authors not present in `known_user_ids`.
    pub users: Vec<User>,
}

/// Fetches the authenticated user's active reminders, hydrates distinct target posts with bounded
/// concurrency, and best-effort resolves any unknown post authors.
///
/// Per-post fetch failures (e.g. deleted or inaccessible posts) are logged at `tracing::debug!`
/// and leave [`ReminderEntry::post`] as `None` rather than failing the whole list.
///
/// # Errors
///
/// Returns [`LoadError`] if `GET /api/v4/users/me/reminders` fails.
pub async fn load_reminders<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    known_user_ids: &HashSet<Uuid, S>,
) -> Result<LoadedReminders, LoadError> {
    let raw_reminders = call_api("list_reminders", api.list_reminders(subdomain)).await?;
    if raw_reminders.is_empty() {
        return Ok(LoadedReminders {
            entries: Vec::new(),
            users: Vec::new(),
        });
    }

    let distinct_post_ids: Vec<Uuid> = raw_reminders
        .iter()
        .map(|reminder| reminder.post_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let posts_by_id = fetch_posts_bounded(api, subdomain, distinct_post_ids).await;

    let missing_author_ids: Vec<Uuid> = posts_by_id
        .values()
        .map(|post| post.user_id)
        .filter(|id| !known_user_ids.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let users = match api.get_users_by_ids(subdomain, &missing_author_ids).await {
        Ok(users) => users,
        Err(err) => {
            debug!(
                subdomain = %subdomain,
                count = missing_author_ids.len(),
                error = ?err,
                "failed to resolve reminder post authors; continuing without author enrichment"
            );
            Vec::new()
        }
    };

    let mut entries: Vec<ReminderEntry> = raw_reminders
        .into_iter()
        .map(|reminder| {
            let post = posts_by_id.get(&reminder.post_id).cloned();
            ReminderEntry::from_api(reminder, post)
        })
        .collect();
    sort_reminders(&mut entries);

    Ok(LoadedReminders { entries, users })
}

async fn fetch_posts_bounded(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_ids: Vec<Uuid>,
) -> HashMap<Uuid, kerm_chat_api::models::post::Post> {
    let total = post_ids.len();
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_POST_FETCHES));
    let mut join_set = JoinSet::new();

    for post_id in post_ids {
        let permit = Arc::clone(&semaphore);
        let client = api.clone();
        let sub = subdomain.clone();
        join_set.spawn(async move {
            let Ok(_guard) = permit.acquire_owned().await else {
                return (post_id, None);
            };
            match client.get_post(&sub, post_id).await {
                Ok(post) => (post_id, Some(post)),
                Err(err) => {
                    debug!(
                        subdomain = %sub,
                        %post_id,
                        error = ?err,
                        "failed to fetch reminder target post; leaving preview empty"
                    );
                    (post_id, None)
                }
            }
        });
    }

    let mut posts_by_id = HashMap::with_capacity(total);
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok((post_id, Some(post))) => {
                posts_by_id.insert(post_id, post);
            }
            Ok((_, None)) => {}
            Err(err) => {
                debug!(error = %err, "reminder post fetch task failed");
            }
        }
    }
    posts_by_id
}

/// Sets a reminder on `post_id` (`POST /api/v4/users/me/posts/{post_id}/reminder`).
///
/// # Errors
///
/// Returns [`LoadError`] on transport, HTTP status, or plan-limit failure.
pub async fn set_post_reminder(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    target: ReminderTarget,
) -> Result<(), LoadError> {
    call_api(
        "set_post_reminder",
        api.set_post_reminder(subdomain, post_id, target),
    )
    .await?;
    debug!(subdomain = %subdomain, %post_id, ?target, "post reminder set");
    Ok(())
}

/// Deletes/cancels a reminder by ID (`DELETE /api/v4/users/me/reminders/{reminder_id}`).
///
/// # Errors
///
/// Returns [`LoadError`] on transport or HTTP status failure.
pub async fn delete_reminder(api: &ChatClient, sub: &Subdomain, id: Uuid) -> Result<(), LoadError> {
    call_api("delete_reminder", api.delete_reminder(sub, id)).await
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        io::Write,
        net::{Shutdown, TcpListener},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use kerm_chat_api::{
        BearerToken, ChatClient, HostResolver, ReminderPreset, ReminderTarget, Subdomain, Url,
    };
    use uuid::Uuid;

    use super::{delete_reminder, load_reminders, set_post_reminder};
    use crate::loader::tests::read_http_request;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn spawn_routed_server<F>(
        max_requests: usize,
        handler: F,
    ) -> TestResult<(ChatClient, Arc<AtomicUsize>)>
    where
        F: Fn(&str) -> (&'static str, String) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let count = Arc::new(AtomicUsize::new(0));
        let count_bg = Arc::clone(&count);
        thread::spawn(move || {
            for _ in 0..max_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let Ok(req_str) = read_http_request(&mut stream) else {
                    break;
                };
                count_bg.fetch_add(1, Ordering::SeqCst);
                let first_line = req_str.lines().next().unwrap_or_default();
                let (status, body) = handler(first_line);
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                    drop(stream.shutdown(Shutdown::Write));
                }
            }
        });
        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_reminders_loader_test")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
        Ok((api, count))
    }

    struct ReminderFixtureIds {
        me: Uuid,
        known_author: Uuid,
        unknown_author: Uuid,
        ch: Uuid,
        post_ok: Uuid,
        post_deleted: Uuid,
        rem_late: Uuid,
        rem_early: Uuid,
        rem_dup_post: Uuid,
    }

    fn build_reminder_fixture_bodies(ids: &ReminderFixtureIds) -> (String, String, String) {
        let reminders = serde_json::json!([
            {
                "id": ids.rem_late,
                "post_id": ids.post_deleted,
                "team_user_id": ids.me,
                "planned_at": "2026-12-21T10:00:00Z"
            },
            {
                "id": ids.rem_early,
                "post_id": ids.post_ok,
                "team_user_id": ids.me,
                "planned_at": "2026-12-20T09:00:00Z"
            },
            {
                "id": ids.rem_dup_post,
                "post_id": ids.post_ok,
                "team_user_id": ids.me,
                "planned_at": "2026-12-20T12:00:00Z"
            }
        ])
        .to_string();
        let post_ok = serde_json::json!({
            "id": ids.post_ok,
            "channel_id": ids.ch,
            "user_id": ids.unknown_author,
            "message": "Remember this",
            "create_at": 1_700_000_000_000_u64
        })
        .to_string();
        let users = serde_json::json!([
            {
                "id": ids.unknown_author,
                "username": "alice",
                "first_name": "Alice",
                "last_name": "Smith"
            }
        ])
        .to_string();
        (reminders, post_ok, users)
    }

    #[tokio::test]
    async fn load_reminders_hydrates_posts_tolerates_deleted_and_enriches_unknown_authors()
    -> TestResult {
        let ids = ReminderFixtureIds {
            me: Uuid::from_u128(1),
            known_author: Uuid::from_u128(2),
            unknown_author: Uuid::from_u128(3),
            ch: Uuid::from_u128(10),
            post_ok: Uuid::from_u128(20),
            post_deleted: Uuid::from_u128(21),
            rem_late: Uuid::from_u128(30),
            rem_early: Uuid::from_u128(31),
            rem_dup_post: Uuid::from_u128(32),
        };
        let (reminders_body, post_ok_body, users_body) = build_reminder_fixture_bodies(&ids);
        let (post_ok, post_deleted) = (ids.post_ok, ids.post_deleted);

        let (api, requests) = spawn_routed_server(4, move |line| {
            if line.starts_with("GET /api/v4/users/me/reminders ") {
                ("200 OK", reminders_body.clone())
            } else if line.starts_with(&format!("GET /api/v4/posts/{post_ok} ")) {
                ("200 OK", post_ok_body.clone())
            } else if line.starts_with(&format!("GET /api/v4/posts/{post_deleted} ")) {
                ("404 Not Found", r#"{"message":"post deleted"}"#.to_owned())
            } else if line.starts_with("POST /api/v4/users/ids ") {
                ("200 OK", users_body.clone())
            } else {
                (
                    "500 Internal Server Error",
                    r#"{"message":"unexpected"}"#.to_owned(),
                )
            }
        })?;

        let sub = Subdomain::parse("acme")?;
        let known = HashSet::from([ids.known_author]);
        let loaded = load_reminders(&api, &sub, &known).await?;

        // 1 list_reminders + 2 distinct posts + 1 get_users_by_ids
        assert_eq!(requests.load(Ordering::SeqCst), 4);
        assert_eq!(loaded.entries.len(), 3);
        assert_eq!(loaded.entries[0].id, ids.rem_early);
        assert_eq!(
            loaded.entries[0].post.as_ref().map(|p| p.message.as_str()),
            Some("Remember this")
        );
        assert_eq!(loaded.entries[1].id, ids.rem_dup_post);
        assert!(loaded.entries[1].post.is_some());
        assert_eq!(loaded.entries[2].id, ids.rem_late);
        assert!(loaded.entries[2].post.is_none());
        assert_eq!(loaded.users.len(), 1);
        assert_eq!(loaded.users[0].id, ids.unknown_author);
        Ok(())
    }

    #[tokio::test]
    async fn set_and_delete_reminder_forward_to_api() -> TestResult {
        let post_id = Uuid::from_u128(40);
        let rem_id = Uuid::from_u128(41);
        let (api, requests) = spawn_routed_server(2, move |line| {
            if line.starts_with(&format!("POST /api/v4/users/me/posts/{post_id}/reminder ")) {
                ("201 Created", r#"{"status":"pending"}"#.to_owned())
            } else if line.starts_with(&format!("DELETE /api/v4/users/me/reminders/{rem_id} ")) {
                ("200 OK", r#"{"status":"OK"}"#.to_owned())
            } else {
                (
                    "500 Internal Server Error",
                    r#"{"message":"unexpected"}"#.to_owned(),
                )
            }
        })?;
        let sub = Subdomain::parse("acme")?;

        set_post_reminder(
            &api,
            &sub,
            post_id,
            ReminderTarget::Preset(ReminderPreset::Tomorrow),
        )
        .await?;
        delete_reminder(&api, &sub, rem_id).await?;
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        Ok(())
    }
}
