//! Asynchronous file upload + post creation loader.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::post::{CreatePostRequest, Post},
};
use rust_i18n::t;
use tracing::{error, info};
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::{
    action::DraftClearPolicy,
    attachments::{AttachmentSource, PendingAttachment, validate_attachment_size},
};

/// Bundled parameters for [`send_post_with_attachments`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SendAttachmentsParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Option<Uuid>,
    pub(crate) message: String,
    pub(crate) attachments: Vec<PendingAttachment>,
    pub(crate) draft_policy: DraftClearPolicy,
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
    validate_attachment_size(bytes.len() as u64).map_err(|message| LoadError {
        is_unauthorized: false,
        message,
    })?;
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
    validate_attachment_size(meta.len()).map_err(|message| LoadError {
        is_unauthorized: false,
        message,
    })?;
    tokio::fs::read(path).await.map_err(|err| {
        error!(path = %path.display(), error = %err, "failed to read local attachment");
        LoadError {
            is_unauthorized: false,
            message: t!("attach.upload_failed", name = filename).into_owned(),
        }
    })
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
    use rust_i18n::t;
    use uuid::Uuid;

    use super::{read_bounded_local_file, upload_one};
    use crate::attachments::PendingAttachment;

    #[tokio::test]
    async fn read_bounded_local_file_rejects_empty_file_with_empty_file_message() {
        let file_path = std::env::temp_dir().join(format!(
            "kerm-chat-loader-empty-test-{}.txt",
            std::process::id()
        ));
        assert!(std::fs::write(&file_path, b"").is_ok());

        let result = read_bounded_local_file(&file_path, "empty.txt").await;
        assert!(std::fs::remove_file(&file_path).is_ok());

        let err = result.err();
        assert_eq!(
            err.as_ref().map(|e| e.message.as_str()),
            Some(t!("attach.empty_file").as_ref())
        );
        assert_ne!(
            err.as_ref().map(|e| e.message.as_str()),
            Some(t!("attach.too_large").as_ref())
        );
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
            err.as_ref().map(|e| e.message.as_str()),
            Some(t!("attach.empty_file").as_ref())
        );
        assert_ne!(
            err.as_ref().map(|e| e.message.as_str()),
            Some(t!("attach.too_large").as_ref())
        );
        Ok(())
    }
}
