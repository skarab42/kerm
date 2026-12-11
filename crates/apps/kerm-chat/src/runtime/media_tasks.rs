//! Asynchronous in-TUI media preview download & decoding tasks.

use kerm_chat_api::{ChatClient, Subdomain};
use rust_i18n::t;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::{
    action::{Action, MediaAction},
    attachments::decode_image_frames,
    loader::{LoadError, download_file, download_file_prefix},
    state::{MediaPreviewContent, PreviewSource},
};

/// Maximum bytes decoded for in-TUI text/Markdown preview (64 `KiB`).
const MAX_TEXT_PREVIEW_BYTES: usize = 64 * 1024;

/// Maximum bytes downloaded for unauthenticated external thumbnail preview (10 `MiB`).
const MAX_EXTERNAL_IMAGE_BYTES: usize = 10 * 1024 * 1024;

pub(super) fn spawn_load_media_preview(
    ctx: &RuntimeContext,
    generation: u64,
    request_id: u64,
    subdomain: Subdomain,
    source: PreviewSource,
) {
    let api = ctx.api.clone();
    let external_http = ctx.external_http.clone();
    let env_display = ctx.env_display();
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let action =
            match load_preview_content(api.as_ref(), external_http.as_ref(), &subdomain, source)
                .await
            {
                Ok(content) => Action::Media(MediaAction::PreviewLoaded {
                    request_id,
                    content,
                }),
                Err(err) => load_error_to_action_with(err, &env_display, generation, |message| {
                    Action::Media(MediaAction::PreviewLoaded {
                        request_id,
                        content: MediaPreviewContent::Error(message),
                    })
                }),
            };
        send_action(&tx, action).await;
    });
}

/// Returns `Ok(content)` for preview completion or non-API errors, or `Err(LoadError)` on API failure.
async fn load_preview_content(
    api: Option<&ChatClient>,
    external_http: Option<&reqwest::Client>,
    subdomain: &Subdomain,
    source: PreviewSource,
) -> Result<MediaPreviewContent, LoadError> {
    match source {
        PreviewSource::Attachment {
            file_id,
            is_text,
            is_markdown,
            ..
        } => {
            let Some(api) = api else {
                return Ok(MediaPreviewContent::Error(
                    t!("error.unexpected").into_owned(),
                ));
            };
            let bytes = if is_text {
                download_file_prefix(api, subdomain, &file_id, MAX_TEXT_PREVIEW_BYTES).await?
            } else {
                download_file(api, subdomain, &file_id).await?
            };
            if is_text {
                return Ok(MediaPreviewContent::Text {
                    raw: String::from_utf8_lossy(&bytes).into_owned(),
                    scroll: 0,
                    is_markdown,
                });
            }
            Ok(decode_preview_image(bytes).await)
        }
        PreviewSource::ExternalImage { url } => {
            let Some(client) = external_http else {
                return Ok(MediaPreviewContent::Error(
                    t!("media.preview_decode_failed").into_owned(),
                ));
            };
            match fetch_external_image_bytes(client, &url, MAX_EXTERNAL_IMAGE_BYTES).await {
                Ok(bytes) => Ok(decode_preview_image(bytes).await),
                Err(msg) => Ok(MediaPreviewContent::Error(msg)),
            }
        }
    }
}

async fn decode_preview_image(bytes: Vec<u8>) -> MediaPreviewContent {
    let decoded = tokio::task::spawn_blocking(move || decode_image_frames(&bytes))
        .await
        .unwrap_or_else(|err| {
            tracing::warn!(error = %err, "image preview decode task failed");
            Err(t!("media.preview_decode_failed").into_owned())
        });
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

pub(super) async fn fetch_external_image_bytes(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|_| t!("error.network").into_owned())?;
    if !resp.status().is_success() {
        return Err(t!("media.preview_decode_failed").into_owned());
    }
    if resp
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(t!("attach.too_large").into_owned());
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?
    {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(t!("attach.too_large").into_owned());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::fetch_external_image_bytes;

    #[tokio::test]
    async fn fetch_external_image_aborts_streaming_body_exceeding_cap()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;

        let server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req = [0_u8; 512];
                if sock.read(&mut req).await.is_err() {
                    return;
                }
                let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
                if sock.write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                let chunk = vec![b'A'; 4096];
                for _ in 0..8 {
                    let prefix = format!("{:x}\r\n", chunk.len());
                    if sock.write_all(prefix.as_bytes()).await.is_err() {
                        break;
                    }
                    if sock.write_all(&chunk).await.is_err() {
                        break;
                    }
                    if sock.write_all(b"\r\n").await.is_err() {
                        break;
                    }
                }
                drop(sock.write_all(b"0\r\n\r\n").await);
            }
        });

        let client = kerm_core::http_client_builder("kerm-test/0.1", Duration::from_secs(5))
            .https_only(false)
            .build()?;
        let res = fetch_external_image_bytes(&client, &format!("http://{addr}/img"), 8192).await;
        assert!(res.is_err());
        server.abort();
        Ok(())
    }
}
