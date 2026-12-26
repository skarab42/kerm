//! Asynchronous file upload + post creation loader.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::post::{CreatePostMetadata, CreatePostRequest, Post, PostPriority},
};
use tracing::{error, info};
use uuid::Uuid;

use super::{LoadError, LoadErrorReason, log_and_format_error};
use crate::attachments::{
    AttachmentSizeError, AttachmentSource, PendingAttachment, check_attachment_size,
};

/// Domain request payload for [`send_post_with_attachments`].
#[derive(Debug, PartialEq, Eq)]
pub struct AttachmentPostRequest {
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Optional root post ID for thread replies.
    pub root_post_id: Option<Uuid>,
    /// Message text body.
    pub message: String,
    /// Pending attachments to upload before creating the post.
    pub attachments: Vec<PendingAttachment>,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    pub priority: Option<PostPriority>,
}

/// Uploads every attachment in `attachments` (`POST /api/v4/files`) and returns their server-assigned IDs.
///
/// # Errors
///
/// Returns [`LoadError`] if reading, validating, or uploading any attachment fails.
pub async fn upload_pending_attachments(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    attachments: Vec<PendingAttachment>,
) -> Result<Vec<String>, LoadError> {
    let mut file_ids = Vec::with_capacity(attachments.len());
    for attachment in attachments {
        let id = upload_one(api, subdomain, channel_id, attachment).await?;
        file_ids.push(id);
    }
    Ok(file_ids)
}

/// Uploads every attachment in `request.attachments` (`POST /api/v4/files`), then creates
/// the post (`POST /api/v4/posts`) referencing their server-assigned `file_ids`.
///
/// # Errors
///
/// Returns [`LoadError`] if reading, validating, uploading an attachment, or creating the post
/// fails.
pub async fn send_post_with_attachments(
    api: &ChatClient,
    request: AttachmentPostRequest,
) -> Result<Post, LoadError> {
    let file_ids = upload_pending_attachments(
        api,
        &request.subdomain,
        request.channel_id,
        request.attachments,
    )
    .await?;

    let metadata = request
        .root_post_id
        .is_none()
        .then_some(request.priority)
        .flatten()
        .and_then(PostPriority::normalized)
        .map(|priority| CreatePostMetadata { priority });
    let body = CreatePostRequest {
        channel_id: request.channel_id,
        message: request.message,
        root_id: request.root_post_id,
        file_ids,
        metadata,
    };
    let post = api
        .create_post(&request.subdomain, &body)
        .await
        .map_err(|err| log_and_format_error("create_post_with_files", &err))?;
    info!(
        channel_id = %request.channel_id,
        post_id = %post.id,
        files = post.file_ids.len(),
        "post with attachments sent"
    );
    Ok(post)
}

/// Downloads a file attachment (`GET /api/v4/files/:fileId`) with structured error logging.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn download_file(
    api: &ChatClient,
    subdomain: &Subdomain,
    file_id: &str,
) -> Result<Vec<u8>, LoadError> {
    api.download_file(subdomain, file_id)
        .await
        .map_err(|err| log_and_format_error("download_file", &err))
}

/// Streams at most `max_bytes` of a file attachment for in-TUI text preview.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn download_file_prefix(
    api: &ChatClient,
    subdomain: &Subdomain,
    file_id: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, LoadError> {
    api.download_file_prefix(subdomain, file_id, max_bytes)
        .await
        .map_err(|err| log_and_format_error("download_file_prefix", &err))
}

async fn upload_one(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    attachment: PendingAttachment,
) -> Result<String, LoadError> {
    let bytes = match attachment.source {
        AttachmentSource::Bytes(bytes) => bytes,
        AttachmentSource::Path(path) => {
            read_bounded_local_file(&path, &attachment.filename).await?
        }
    };
    validate_size(bytes.len() as u64)?;
    let resp = api
        .upload_file(subdomain, channel_id, &attachment.filename, bytes)
        .await
        .map_err(|err| log_and_format_error("upload_file", &err))?;
    resp.file_infos
        .into_iter()
        .next()
        .map(|info| info.id)
        .ok_or_else(|| {
            LoadError::other(LoadErrorReason::AttachmentUploadFailed(attachment.filename))
        })
}

fn validate_size(size: u64) -> Result<(), LoadError> {
    check_attachment_size(size).map_err(|err| {
        LoadError::other(match err {
            AttachmentSizeError::Empty => LoadErrorReason::AttachmentEmpty,
            AttachmentSizeError::TooLarge => LoadErrorReason::AttachmentTooLarge,
        })
    })
}

async fn read_bounded_local_file(
    path: &std::path::Path,
    filename: &str,
) -> Result<Vec<u8>, LoadError> {
    let meta = tokio::fs::metadata(path).await.map_err(|err| {
        error!(%filename, error = %err, "failed to stat local attachment");
        LoadError::other(LoadErrorReason::AttachmentUploadFailed(filename.to_owned()))
    })?;
    validate_size(meta.len())?;
    tokio::fs::read(path).await.map_err(|err| {
        error!(%filename, error = %err, "failed to read local attachment");
        LoadError::other(LoadErrorReason::AttachmentUploadFailed(filename.to_owned()))
    })
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
    use uuid::Uuid;

    use super::{LoadErrorReason, read_bounded_local_file, upload_one};
    use crate::attachments::PendingAttachment;

    #[tokio::test]
    async fn read_bounded_local_file_rejects_empty_file_with_empty_file_message()
    -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let file_path = tmp.path().join("empty.txt");
        std::fs::write(&file_path, b"")?;

        let result = read_bounded_local_file(&file_path, "empty.txt").await;
        let err = result.err();
        assert_eq!(
            err.as_ref().map(|e| &e.reason),
            Some(&LoadErrorReason::AttachmentEmpty)
        );
        Ok(())
    }

    #[tokio::test]
    async fn upload_one_rejects_empty_bytes_with_empty_file_message()
    -> Result<(), Box<dyn std::error::Error>> {
        let url = Url::parse("http://127.0.0.1:9")?;
        let token = BearerToken::parse("ik_files_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
        let sub = Subdomain::parse("acme")?;
        let empty = PendingAttachment::from_bytes("empty.png".to_owned(), Vec::new());

        let result = upload_one(&api, &sub, Uuid::from_u128(1), empty).await;
        let err = result.err();
        assert_eq!(
            err.as_ref().map(|e| &e.reason),
            Some(&LoadErrorReason::AttachmentEmpty)
        );
        Ok(())
    }

    type CaptureServer = (Url, std::sync::mpsc::Receiver<String>);

    fn spawn_capture_server(
        responses: [String; 2],
    ) -> Result<CaptureServer, Box<dyn std::error::Error>> {
        use std::{
            io::Write,
            net::{Shutdown, TcpListener},
            sync::mpsc,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for body in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let Ok(req) = super::super::tests::read_http_request(&mut stream) else {
                    return;
                };
                drop(tx.send(req));
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                    drop(stream.shutdown(Shutdown::Write));
                }
            }
        });
        Ok((Url::parse(&format!("http://{addr}"))?, rx))
    }

    async fn run_attachment_post_capture(
        root_post_id: Option<Uuid>,
        priority: Option<kerm_chat_api::PostPriority>,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let (ch_id, post_id, user_id) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
        );
        let post_resp = format!(
            r#"{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"hi","create_at":1700000000000,"file_ids":["f1"]}}"#
        );
        let (url, rx) = spawn_capture_server([
            r#"{"file_infos":[{"id":"f1","name":"a.txt"}]}"#.to_owned(),
            post_resp,
        ])?;
        let api = ChatClient::with_resolver(
            &BearerToken::parse("ik_files_priority_token")?,
            HostResolver::with_overrides(url.clone(), url),
        )?;
        let req = super::AttachmentPostRequest {
            subdomain: Subdomain::parse("acme")?,
            channel_id: ch_id,
            root_post_id,
            message: "hi".to_owned(),
            attachments: vec![PendingAttachment::from_bytes(
                "a.txt".to_owned(),
                b"ok".to_vec(),
            )],
            priority,
        };
        let _post = super::send_post_with_attachments(&api, req).await?;
        let _upload_req = rx.recv()?;
        Ok(rx.recv()?)
    }

    #[tokio::test]
    async fn send_post_with_attachments_sends_priority_for_root_and_omits_for_thread_reply()
    -> Result<(), Box<dyn std::error::Error>> {
        use kerm_chat_api::{PostPriority, PostPriorityLevel};

        let urgent = Some(PostPriority {
            priority: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        });

        let root_req = run_attachment_post_capture(None, urgent.clone()).await?;
        assert!(root_req.contains(r#""metadata":{"priority""#));
        assert!(root_req.contains(r#""priority":"urgent""#));

        let reply_req = run_attachment_post_capture(Some(Uuid::from_u128(99)), urgent).await?;
        assert!(!reply_req.contains(r#""metadata""#));
        assert!(!reply_req.contains(r#""priority""#));
        Ok(())
    }
}
