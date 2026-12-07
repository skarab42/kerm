//! Asynchronous in-TUI media preview download & decoding tasks.

use std::time::Duration;

use kerm_chat_api::{ChatClient, Subdomain};
use rust_i18n::t;

use super::RuntimeContext;
use crate::{
    action::Action,
    attachments::decode_image_frames,
    state::{MediaPreviewContent, PreviewSource},
};

/// Maximum bytes decoded for in-TUI text/Markdown preview (64 `KiB`).
const MAX_TEXT_PREVIEW_BYTES: usize = 64 * 1024;

/// Maximum bytes downloaded for unauthenticated external thumbnail preview (10 `MiB`).
const MAX_EXTERNAL_IMAGE_BYTES: usize = 10 * 1024 * 1024;

pub(super) fn spawn_load_media_preview(
    ctx: &RuntimeContext,
    request_id: u64,
    subdomain: Subdomain,
    source: PreviewSource,
) {
    let api = ctx.api.clone();
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let content = load_preview_content(api.as_ref(), &subdomain, source).await;
        let _ = tx
            .send(Action::MediaPreviewLoaded {
                request_id,
                content,
            })
            .await;
    });
}

async fn load_preview_content(
    api: Option<&ChatClient>,
    subdomain: &Subdomain,
    source: PreviewSource,
) -> MediaPreviewContent {
    match source {
        PreviewSource::Attachment {
            file_id,
            is_text,
            is_markdown,
            ..
        } => {
            let Some(api) = api else {
                return MediaPreviewContent::Error(t!("error.unexpected").into_owned());
            };
            let bytes = match api.download_file(subdomain, &file_id).await {
                Ok(b) => b,
                Err(err) => {
                    return MediaPreviewContent::Error(crate::loader::format_api_error(&err));
                }
            };
            if is_text {
                let slice = &bytes[..bytes.len().min(MAX_TEXT_PREVIEW_BYTES)];
                return MediaPreviewContent::Text {
                    raw: String::from_utf8_lossy(slice).into_owned(),
                    scroll: 0,
                    is_markdown,
                };
            }
            decode_preview_image(bytes).await
        }
        PreviewSource::ExternalImage { url } => match fetch_external_image_bytes(&url).await {
            Ok(bytes) => decode_preview_image(bytes).await,
            Err(msg) => MediaPreviewContent::Error(msg),
        },
    }
}

async fn decode_preview_image(bytes: Vec<u8>) -> MediaPreviewContent {
    let decoded = tokio::task::spawn_blocking(move || decode_image_frames(&bytes))
        .await
        .unwrap_or_else(|_| Err(t!("media.preview_decode_failed").into_owned()));
    match decoded {
        Ok(frames) => {
            let (width, height) = frames.first().map_or((0, 0), |f| (f.width, f.height));
            MediaPreviewContent::Image {
                frames,
                frame_idx: 0,
                width,
                height,
            }
        }
        Err(msg) => MediaPreviewContent::Error(msg),
    }
}

async fn fetch_external_image_bytes(url: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("kerm-chat/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|_| t!("error.network").into_owned())?;
    if !resp.status().is_success() {
        return Err(t!("media.preview_decode_failed").into_owned());
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?;
    if bytes.len() > MAX_EXTERNAL_IMAGE_BYTES {
        return Err(t!("attach.too_large").into_owned());
    }
    Ok(bytes.to_vec())
}
