//! Asynchronous file upload + post creation loader.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::post::{CreatePostRequest, Post},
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

    let body = CreatePostRequest {
        channel_id: request.channel_id,
        message: request.message,
        root_id: request.root_post_id,
        file_ids,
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
        error!(path = %path.display(), error = %err, "failed to stat local attachment");
        LoadError::other(LoadErrorReason::AttachmentUploadFailed(filename.to_owned()))
    })?;
    validate_size(meta.len())?;
    tokio::fs::read(path).await.map_err(|err| {
        error!(path = %path.display(), error = %err, "failed to read local attachment");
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
}
