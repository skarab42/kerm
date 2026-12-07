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

async fn upload_one(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    attachment: PendingAttachment,
) -> Result<String, LoadError> {
    let bytes = match attachment.source {
        AttachmentSource::Bytes(bytes) => bytes,
        AttachmentSource::Path(path) => tokio::fs::read(&path).await.map_err(|err| {
            error!(path = %path.display(), error = %err, "failed to read local attachment");
            LoadError {
                is_unauthorized: false,
                message: t!("attach.upload_failed", name = attachment.filename.as_str())
                    .into_owned(),
            }
        })?,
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
