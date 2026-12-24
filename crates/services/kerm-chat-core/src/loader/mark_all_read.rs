//! Bounded-concurrency mark-all-read loader shared across kChat clients.

use kerm_chat_api::{ChatClient, Subdomain};
use tokio::task::{JoinError, JoinSet};
use uuid::Uuid;

/// Maximum number of concurrent `view_channel` API calls issued during mark-all-read.
pub const MARK_ALL_READ_CONCURRENCY: usize = 4;

/// Marks every channel in `channel_ids` as viewed (bounded to [`MARK_ALL_READ_CONCURRENCY`]
/// in-flight requests) and optionally marks all followed threads in `team_id` as read.
///
/// Returns the total number of individual API calls that failed (partial failures do not abort
/// remaining channels or threads).
pub async fn mark_all_read(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    channel_ids: Vec<Uuid>,
    include_threads: bool,
) -> usize {
    let mut join_set = JoinSet::new();
    let mut failed_count: usize = 0;

    for channel_id in channel_ids {
        if join_set.len() >= MARK_ALL_READ_CONCURRENCY
            && let Some(res) = join_set.join_next().await
        {
            failed_count += count_task_failure(res);
        }
        let client = api.clone();
        let sub = subdomain.clone();
        join_set.spawn(async move { view_single_channel(&client, &sub, channel_id).await });
    }
    while let Some(res) = join_set.join_next().await {
        failed_count += count_task_failure(res);
    }

    if include_threads && let Err(err) = api.mark_all_threads_read(subdomain, team_id).await {
        tracing::warn!(
            %team_id,
            error = %err,
            "failed to mark all threads as read during mark-all-read"
        );
        failed_count += 1;
    }

    failed_count
}

async fn view_single_channel(api: &ChatClient, subdomain: &Subdomain, channel_id: Uuid) -> usize {
    match api.view_channel(subdomain, channel_id, None).await {
        Ok(_) => 0,
        Err(err) => {
            tracing::warn!(
                %channel_id,
                error = %err,
                "failed to mark channel as read during mark-all-read"
            );
            1
        }
    }
}

fn count_task_failure(res: Result<usize, JoinError>) -> usize {
    match res {
        Ok(failed) => failed,
        Err(err) => {
            tracing::warn!(error = %err, "mark-all-read channel worker task failed");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        net::{Shutdown, TcpListener},
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
    use uuid::Uuid;

    use super::mark_all_read;
    use crate::loader::tests::read_http_request;

    fn http_json(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    struct ScriptedApi {
        api: ChatClient,
        sub: Subdomain,
        count: Arc<AtomicUsize>,
        paths: Arc<Mutex<Vec<String>>>,
    }

    fn spawn_scripted_api(
        responder: impl Fn(&str) -> String + Send + 'static,
        expected_requests: usize,
    ) -> Result<ScriptedApi, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let count = Arc::new(AtomicUsize::new(0));
        let paths = Arc::new(Mutex::new(Vec::new()));
        let count_bg = Arc::clone(&count);
        let paths_bg = Arc::clone(&paths);
        thread::spawn(move || {
            for _ in 0..expected_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let Ok(raw) = read_http_request(&mut stream) else {
                    return;
                };
                let req_line = raw.lines().next().unwrap_or_default().to_owned();
                if let Ok(mut guard) = paths_bg.lock() {
                    guard.push(req_line);
                }
                count_bg.fetch_add(1, Ordering::SeqCst);
                let resp = responder(&raw);
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                    drop(stream.shutdown(Shutdown::Write));
                }
            }
        });
        let base = Url::parse(&format!("http://{addr}"))?;
        let resolver = HostResolver::with_overrides(base.clone(), base);
        let api =
            ChatClient::with_resolver(&BearerToken::parse("ik_mark_all_read_test")?, resolver)?;
        Ok(ScriptedApi {
            api,
            sub: Subdomain::parse("acme")?,
            count,
            paths,
        })
    }

    #[tokio::test]
    async fn mark_all_read_succeeds_with_and_without_threads()
    -> Result<(), Box<dyn std::error::Error>> {
        let team_id = Uuid::from_u128(10);
        let channels = vec![Uuid::from_u128(1), Uuid::from_u128(2)];
        let mock = spawn_scripted_api(|_| http_json("200 OK", r#"{"status":"OK"}"#), 5)?;

        let failed_no_threads =
            mark_all_read(&mock.api, &mock.sub, team_id, channels.clone(), false).await;
        assert_eq!(failed_no_threads, 0);
        assert_eq!(mock.count.load(Ordering::SeqCst), 2);

        let failed_with_threads =
            mark_all_read(&mock.api, &mock.sub, team_id, channels, true).await;
        assert_eq!(failed_with_threads, 0);
        assert_eq!(mock.count.load(Ordering::SeqCst), 5);
        assert!(
            mock.paths
                .lock()
                .is_ok_and(|g| g.iter().any(|line| line.contains("/threads/read")))
        );
        Ok(())
    }

    #[tokio::test]
    async fn mark_all_read_counts_partial_channel_and_thread_failures()
    -> Result<(), Box<dyn std::error::Error>> {
        let team_id = Uuid::from_u128(20);
        let ch_ok = Uuid::from_u128(101);
        let ch_fail = Uuid::from_u128(102);
        let ch_fail_str = ch_fail.to_string();

        let mock = spawn_scripted_api(
            move |raw| {
                if raw.contains(&ch_fail_str) || raw.contains("/threads/read") {
                    http_json("500 Internal Server Error", r#"{"message":"boom"}"#)
                } else {
                    http_json("200 OK", r#"{"status":"OK"}"#)
                }
            },
            3,
        )?;

        let failed = mark_all_read(&mock.api, &mock.sub, team_id, vec![ch_ok, ch_fail], true).await;
        assert_eq!(failed, 2);
        assert_eq!(mock.count.load(Ordering::SeqCst), 3);
        Ok(())
    }
}
