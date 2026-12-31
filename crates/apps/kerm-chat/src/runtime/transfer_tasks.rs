//! Asynchronous attachment upload/download, clipboard image, and OS URL opener tasks.

use kerm_chat_core::{
    attachments::{
        ClipboardImageError, open_target_in_os, read_clipboard_image, save_bytes_to_downloads,
        save_bytes_to_temp_open,
    },
    loader::{AttachmentPostRequest, download_file, send_post_with_attachments},
};
use rust_i18n::t;

use super::{
    RuntimeContext, load_error_to_action, send_action,
    thread_tasks::{post_or_reply_sent_action, reply_error_action},
};
use crate::action::{
    Action, ClipboardTarget, MediaAction, ReplyOrigin, SendAttachmentsParams,
    params::{CopyKind, DownloadAttachmentParams},
};

pub(super) fn spawn_send_message_with_attachments(
    ctx: &RuntimeContext,
    params: SendAttachmentsParams,
) {
    let (generation, channel_id, root_post_id) =
        (params.generation, params.channel_id, params.root_post_id);
    let reply_origin = root_post_id.and_then(|_| {
        params.sender_user_id.map(|sender_user_id| ReplyOrigin {
            generation,
            subdomain: params.subdomain.clone(),
            sender_user_id,
        })
    });
    let draft_policy = params.draft_policy;
    let request = AttachmentPostRequest {
        subdomain: params.subdomain,
        channel_id: params.channel_id,
        root_post_id: params.root_post_id,
        message: params.message,
        attachments: params.attachments,
        priority: params.priority,
    };
    if ctx.api.is_none() {
        return;
    }
    let progress = ctx.begin_progress();
    ctx.spawn_api_result_or(
        move |api| async move {
            let _progress = progress;
            send_post_with_attachments(&api, request).await
        },
        move |post| post_or_reply_sent_action(generation, reply_origin, post, draft_policy),
        move |err, env| {
            root_post_id.map_or_else(
                || load_error_to_action(&err, env, generation, Some(channel_id), None),
                |root_id| reply_error_action(&err, env, generation, channel_id, root_id),
            )
        },
    );
}

pub(super) fn spawn_read_clipboard_image(ctx: &RuntimeContext, target: ClipboardTarget) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(read_clipboard_image)
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "clipboard image read task failed");
                Err(ClipboardImageError::Unavailable)
            })
            .map_err(crate::i18n::format_clipboard_image_error);
        send_action(
            &tx,
            Action::Media(MediaAction::ClipboardImageRead { target, result }),
        )
        .await;
    });
}

pub(super) fn spawn_download_attachment(ctx: &RuntimeContext, params: DownloadAttachmentParams) {
    if ctx.api.is_none() {
        return;
    }
    let progress = ctx.begin_progress();
    ctx.spawn_api_action(move |api, env_display| async move {
        let _progress = progress;
        let action = match download_file(&api, &params.subdomain, &params.file_id).await {
            Ok(bytes) => {
                finish_attachment_transfer(params.filename, bytes, params.open_after).await
            }
            Err(load_err) => {
                load_error_to_action(&load_err, &env_display, params.generation, None, None)
            }
        };
        Some(action)
    });
}

fn join_open_failed(
    err: &tokio::task::JoinError,
    name: String,
    context: &str,
) -> kerm_chat_core::attachments::FileSaveError {
    tracing::warn!(error = %err, "{context} task failed");
    kerm_chat_core::attachments::FileSaveError::OpenFailed(name)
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
    .unwrap_or_else(|err| Err(join_open_failed(&err, name_for_err, "attachment save/open")));

    match res {
        Ok(message) => Action::Media(MediaAction::Notice {
            is_error: false,
            message,
        }),
        Err(err) => Action::Media(MediaAction::FileSaveError(err)),
    }
}

pub(super) fn spawn_open_url(ctx: &RuntimeContext, url: String) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let name = url.clone();
        let res = tokio::task::spawn_blocking(move || open_target_in_os(&url))
            .await
            .unwrap_or_else(|err| Err(join_open_failed(&err, name.clone(), "OS URL open")));
        let action = match res {
            Ok(()) => Action::Media(MediaAction::Notice {
                is_error: false,
                message: t!("media.opened", name = name.as_str()).into_owned(),
            }),
            Err(err) => Action::Media(MediaAction::FileSaveError(err)),
        };
        send_action(&tx, action).await;
    });
}

fn copy_notice_action(succeeded: bool, kind: CopyKind) -> Action {
    if succeeded {
        let key = match kind {
            CopyKind::Text => "messages.copied",
            CopyKind::CodeBlock => "messages.copied_code",
            CopyKind::Permalink => "messages.permalink_copied",
            CopyKind::ChannelPermalink => "channel_info.link_copied",
            CopyKind::PostId => "messages.post_id_copied",
            CopyKind::PreviewContent => "media.preview_copied",
            CopyKind::InfoCard => "messages.copied_info_card",
        };
        Action::Media(MediaAction::Notice {
            is_error: false,
            message: t!(key).into_owned(),
        })
    } else {
        Action::Media(MediaAction::Notice {
            is_error: true,
            message: t!("messages.copy_failed").into_owned(),
        })
    }
}

pub(super) fn spawn_copy_to_clipboard(ctx: &RuntimeContext, text: String, kind: CopyKind) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let succeeded =
            match tokio::task::spawn_blocking(move || kerm_tui::copy_to_clipboard(&text)).await {
                Ok(Ok(_route)) => true,
                Ok(Err(err)) => {
                    tracing::debug!(error = %err, "clipboard copy failed");
                    false
                }
                Err(err) => {
                    tracing::debug!(error = %err, "clipboard copy task failed");
                    false
                }
            };
        send_action(&tx, copy_notice_action(succeeded, kind)).await;
    });
}

pub(super) fn dispatch_media_effect(ctx: &RuntimeContext, effect: crate::action::MediaEffect) {
    match effect {
        crate::action::MediaEffect::ReadClipboardImage(target) => {
            spawn_read_clipboard_image(ctx, target);
        }
        crate::action::MediaEffect::CopyToClipboard { text, kind } => {
            spawn_copy_to_clipboard(ctx, text, kind);
        }
        crate::action::MediaEffect::DownloadAttachment(params) => {
            spawn_download_attachment(ctx, params);
        }
        crate::action::MediaEffect::OpenUrl(url) => spawn_open_url(ctx, url),
        crate::action::MediaEffect::LoadPreview {
            generation,
            request_id,
            subdomain,
            has_image_proxy,
            source,
        } => super::media_tasks::spawn_load_media_preview(
            ctx,
            (generation, request_id, has_image_proxy),
            subdomain,
            source,
        ),
        crate::action::MediaEffect::LoadInlineImage {
            generation,
            subdomain,
            has_image_proxy,
            url,
        } => super::media_tasks::spawn_load_inline_image(
            ctx,
            generation,
            subdomain,
            has_image_proxy,
            url,
        ),
    }
}

#[cfg(test)]
mod tests {
    use rust_i18n::t;

    use super::copy_notice_action;
    use crate::action::{Action, MediaAction, params::CopyKind};

    #[test]
    fn copy_notice_maps_all_copy_kinds_on_success() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let cases = [
            (CopyKind::Text, "messages.copied"),
            (CopyKind::CodeBlock, "messages.copied_code"),
            (CopyKind::Permalink, "messages.permalink_copied"),
            (CopyKind::ChannelPermalink, "channel_info.link_copied"),
            (CopyKind::PostId, "messages.post_id_copied"),
            (CopyKind::PreviewContent, "media.preview_copied"),
            (CopyKind::InfoCard, "messages.copied_info_card"),
        ];
        for (kind, expected_key) in cases {
            let action = copy_notice_action(true, kind);
            assert!(
                matches!(
                    action,
                    Action::Media(MediaAction::Notice {
                        is_error: false,
                        ref message,
                    }) if message == &t!(expected_key)
                ),
                "unexpected notice for {kind:?}: {action:?}"
            );
        }
    }

    #[test]
    fn copy_notice_reports_error_on_failure() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        for kind in [
            CopyKind::Text,
            CopyKind::CodeBlock,
            CopyKind::Permalink,
            CopyKind::ChannelPermalink,
            CopyKind::PostId,
            CopyKind::PreviewContent,
            CopyKind::InfoCard,
        ] {
            let action = copy_notice_action(false, kind);
            assert!(
                matches!(
                    action,
                    Action::Media(MediaAction::Notice {
                        is_error: true,
                        ref message,
                    }) if message == &t!("messages.copy_failed")
                ),
                "unexpected failure notice for {kind:?}: {action:?}"
            );
        }
    }
}
