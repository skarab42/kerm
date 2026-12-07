//! Asynchronous file upload + post creation loader.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::post::{CreatePostRequest, Post},
};
use rust_i18n::t;
use tracing::{error, info};
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::attachments::{AttachmentSource, MAX_ATTACHMENT_BYTES, PendingAttachment};

/// Bundled parameters for [`send_post_with_attachments`].
pub(crate) struct SendAttachmentsParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Option<Uuid>,
    pub(crate) message: String,
    pub(crate) attachments: Vec<PendingAttachment>,
}

/// Uploads every attachment in `params.attachments` (`POST /api/v4/files`), then creates
/// the post (`POST /api/v4/posts`) referencing their server-assigned `file_ids`.
pub(crate) async fn send_post_with_attachments(
    api: &ChatClient,
    params: SendAttachmentsParams,
) -> Result<Post, LoadError> {
    let mut file_ids = Vec::with_capacity(params.attachments.len());
    for attachment in params.attachments {
        let id = upload_one(api, &params.subdomain, params.channel_id, attachment).await?;
        file_ids.push(id);
    }

    let request = CreatePostRequest {
        channel_id: params.channel_id,
        message: params.message,
        root_id: params.root_post_id,
        file_ids,
    };
    let post = api
        .create_post(&params.subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_post_with_files", &err))?;
    info!(
        channel_id = %params.channel_id,
        post_id = %post.id,
        files = post.file_ids.len(),
        "post with attachments sent"
    );
    Ok(post)
}

/// Downloads a file attachment (`GET /api/v4/files/:fileId`) with structured error logging.
pub(crate) async fn download_file(
    api: &ChatClient,
    subdomain: &Subdomain,
    file_id: &str,
) -> Result<Vec<u8>, LoadError> {
    api.download_file(subdomain, file_id)
        .await
        .map_err(|err| log_and_format_error("download_file", &err))
}

/// Streams at most `max_bytes` of a file attachment for in-TUI text preview.
pub(crate) async fn download_file_prefix(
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
    if bytes.is_empty() || bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err(LoadError {
            is_unauthorized: false,
            message: t!("attach.too_large").into_owned(),
        });
    }
    let resp = api
        .upload_file(subdomain, channel_id, &attachment.filename, bytes)
        .await
        .map_err(|err| log_and_format_error("upload_file", &err))?;
    resp.file_infos
        .into_iter()
        .next()
        .map(|info| info.id)
        .ok_or_else(|| LoadError {
            is_unauthorized: false,
            message: t!("attach.upload_failed", name = attachment.filename.as_str()).into_owned(),
        })
}

async fn read_bounded_local_file(
    path: &std::path::Path,
    filename: &str,
) -> Result<Vec<u8>, LoadError> {
    let meta = tokio::fs::metadata(path).await.map_err(|err| {
        error!(path = %path.display(), error = %err, "failed to stat local attachment");
        LoadError {
            is_unauthorized: false,
            message: t!("attach.upload_failed", name = filename).into_owned(),
        }
    })?;
    if meta.len() == 0 || meta.len() > MAX_ATTACHMENT_BYTES {
        return Err(LoadError {
            is_unauthorized: false,
            message: t!("attach.too_large").into_owned(),
        });
    }
    tokio::fs::read(path).await.map_err(|err| {
        error!(path = %path.display(), error = %err, "failed to read local attachment");
        LoadError {
            is_unauthorized: false,
            message: t!("attach.upload_failed", name = filename).into_owned(),
        }
    })
}
