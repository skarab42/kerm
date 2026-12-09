//! Asynchronous attachment upload/download, clipboard image, and OS URL opener tasks.

use kerm_chat_api::Subdomain;
use rust_i18n::t;

use super::{RuntimeContext, load_error_to_action};
use crate::{
    action::Action,
    attachments::{
        open_target_in_os, read_clipboard_image, save_bytes_to_downloads, save_bytes_to_temp_open,
    },
    loader::{SendAttachmentsParams, download_file, send_post_with_attachments},
};

pub(super) struct DownloadAttachmentParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) file_id: String,
    pub(super) filename: String,
    pub(super) open_after: bool,
}

pub(super) fn spawn_send_message_with_attachments(
    ctx: &RuntimeContext,
    params: SendAttachmentsParams,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    let generation = params.generation;
    let channel_id = params.channel_id;
    let is_thread = params.root_post_id.is_some();
    tokio::spawn(async move {
        let action = match send_post_with_attachments(&api, params).await {
            Ok(post) if is_thread => Action::ThreadReplySent {
                generation,
                post: Box::new(post),
            },
            Ok(post) => Action::PostSent(Box::new(post)),
            Err(err) => load_error_to_action(err, env_display, generation, Some(channel_id), None),
        };
        let _ = tx.send(action).await;
    });
}

pub(super) fn spawn_read_clipboard_image(ctx: &RuntimeContext, in_thread: bool) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(read_clipboard_image)
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "clipboard image read task failed");
                Err(t!("attach.clipboard_unavailable").into_owned())
            });
        let _ = tx
            .send(Action::ClipboardImageRead { in_thread, result })
            .await;
    });
}

pub(super) fn spawn_download_attachment(ctx: &RuntimeContext, params: DownloadAttachmentParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match download_file(&api, &params.subdomain, &params.file_id).await {
            Ok(bytes) => {
                finish_attachment_transfer(params.filename, bytes, params.open_after).await
            }
            Err(load_err) => {
                load_error_to_action(load_err, env_display, params.generation, None, None)
            }
        };
        let _ = tx.send(action).await;
    });
}

async fn finish_attachment_transfer(filename: String, bytes: Vec<u8>, open_after: bool) -> Action {
    let name_for_err = filename.clone();
    let res = tokio::task::spawn_blocking(move || {
        if open_after {
            let path = save_bytes_to_temp_open(&filename, &bytes)?;
            open_target_in_os(&path.to_string_lossy())?;
            Ok(t!("media.opened", name = filename.as_str()).into_owned())
        } else {
            let path = save_bytes_to_downloads(&filename, &bytes)?;
            Ok(t!("media.saved", path = path.display().to_string()).into_owned())
        }
    })
    .await
    .unwrap_or_else(|err| {
        tracing::warn!(error = %err, filename = %name_for_err, "attachment save/open task failed");
        Err(t!("media.open_failed", name = name_for_err.as_str()).into_owned())
    });

    match res {
        Ok(message) => Action::MediaNotice {
            is_error: false,
            message,
        },
        Err(message) => Action::MediaNotice {
            is_error: true,
            message,
        },
    }
}

pub(super) fn spawn_open_url(ctx: &RuntimeContext, url: String) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let name = url.clone();
        let res = tokio::task::spawn_blocking(move || open_target_in_os(&url))
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "OS URL open task failed");
                Err(t!("media.open_failed", name = name.as_str()).into_owned())
            });
        let action = match res {
            Ok(()) => Action::MediaNotice {
                is_error: false,
                message: t!("media.opened", name = name.as_str()).into_owned(),
            },
            Err(message) => Action::MediaNotice {
                is_error: true,
                message,
            },
        };
        let _ = tx.send(action).await;
    });
}
