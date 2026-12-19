//! Asynchronous in-TUI media preview download & decoding tasks.

use std::{pin::Pin, time::Duration};

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    attachments::{ImageDecodeError, decode_image_frames},
    loader::{LoadError, download_file, download_file_prefix},
};
use rust_i18n::t;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::{
    action::{Action, MediaAction},
    state::{MediaPreviewContent, PreviewSource},
};

/// Per-frame deadline timer for animated GIF media previews.
///
/// Tracks the active `(request_id, frame_idx)` key and arms a single `tokio::time::Sleep`
/// for that frame's exact display duration instead of quantizing to the 150ms UI tick.
#[derive(Default)]
pub(super) struct PreviewFrameTimer {
    armed: Option<(u64, usize)>,
    sleep: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl PreviewFrameTimer {
    /// Synchronizes the timer with the active animated preview frame, resetting the deadline
    /// only when `(request_id, frame_idx)` changes.
    pub(super) fn sync(&mut self, active: Option<(u64, usize, Duration)>) {
        if let Some((request_id, frame_idx, delay)) = active {
            let key = (request_id, frame_idx);
            if self.armed != Some(key) {
                self.armed = Some(key);
                let deadline = tokio::time::Instant::now() + delay;
                if let Some(sleep) = &mut self.sleep {
                    sleep.as_mut().reset(deadline);
                } else {
                    self.sleep = Some(Box::pin(tokio::time::sleep_until(deadline)));
                }
            }
        } else {
            self.armed = None;
        }
    }

    #[cfg(test)]
    fn deadline(&self) -> Option<tokio::time::Instant> {
        self.armed
            .and_then(|_| self.sleep.as_ref().map(|s| s.deadline()))
    }

    /// Waits until the currently armed frame deadline elapses, or pends forever when disarmed.
    pub(super) async fn wait(&mut self) {
        if self.armed.is_none() {
            std::future::pending::<()>().await;
        }
        if let Some(sleep) = &mut self.sleep {
            sleep.as_mut().await;
        } else {
            std::future::pending::<()>().await;
        }
    }
}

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
                Err(err) => load_error_to_action_with(&err, &env_display, generation, |message| {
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
                    scroll_x: 0,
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
            Err(ImageDecodeError::Failed)
        });
    match decoded {
        Ok(frames) => {
            let (width, height) = frames
                .first()
                .map_or((0, 0), |f| (f.frame.width, f.frame.height));
            MediaPreviewContent::Image {
                frames,
                frame_idx: 0,
                width,
                height,
            }
        }
        Err(err) => MediaPreviewContent::Error(crate::i18n::format_image_decode_error(err)),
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

    fn encode_unequal_delay_gif() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        // 2x1 transparent GIF whose cycle (50ms + 100ms = 150ms) divides UI_TICK_INTERVAL.
        let palette: &[u8] = &[0, 0, 0, 255, 0, 0, 0, 0, 255];
        let mut gif_bytes = Vec::new();
        let mut encoder = gif::Encoder::new(&mut gif_bytes, 2, 1, palette)?;
        encoder.set_repeat(gif::Repeat::Infinite)?;

        let mut f0 = gif::Frame::from_indexed_pixels(2, 1, vec![1, 0], Some(0));
        f0.dispose = gif::DisposalMethod::Background;
        f0.delay = 5;
        encoder.write_frame(&f0)?;

        let mut f1 = gif::Frame::from_indexed_pixels(2, 1, vec![0, 2], Some(0));
        f1.dispose = gif::DisposalMethod::Keep;
        f1.delay = 10;
        encoder.write_frame(&f1)?;
        drop(encoder);
        Ok(gif_bytes)
    }

    fn preview_frame_idx(state: &crate::state::AppState) -> Option<usize> {
        match &state.overlay {
            crate::state::Overlay::MediaPreview(p) => match &p.content {
                crate::state::MediaPreviewContent::Image { frame_idx, .. } => Some(*frame_idx),
                _ => None,
            },
            _ => None,
        }
    }

    async fn wait_frame_step(
        timer: &mut super::PreviewFrameTimer,
        state: &mut crate::state::AppState,
        expected_key: (u64, usize, Duration),
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::action::{Action, MediaAction, reduce};

        assert_eq!(state.animated_preview_frame(), Some(expected_key));
        let start = tokio::time::Instant::now();
        timer.sync(state.animated_preview_frame());
        let after_sync = tokio::time::Instant::now();
        let deadline = timer.deadline().ok_or("armed deadline")?;
        assert!(deadline >= start + expected_key.2);
        assert!(deadline <= after_sync + expected_key.2);
        // Redundant sync on same (request_id, frame_idx) must NOT reset the deadline.
        timer.sync(state.animated_preview_frame());
        assert_eq!(timer.deadline(), Some(deadline));
        timer.wait().await;
        assert!(tokio::time::Instant::now() >= deadline);
        reduce(state, Action::Media(MediaAction::AdvancePreviewFrame));
        Ok(())
    }

    #[tokio::test]
    async fn gif_preview_playback_honors_unequal_frame_durations()
    -> Result<(), Box<dyn std::error::Error>> {
        use kerm_tui::ThemePreset;

        use super::{PreviewFrameTimer, decode_preview_image};
        use crate::{
            action::{Action, MediaAction, reduce},
            state::{AppState, LoadStatus, MediaPreviewContent, MediaPreviewState, Overlay},
        };

        let content = decode_preview_image(encode_unequal_delay_gif()?).await;
        let mut state = AppState::new(ThemePreset::default());
        state.load_status = LoadStatus::Ready;
        state.overlay = Overlay::MediaPreview(Box::new(MediaPreviewState {
            request_id: 1,
            subdomain: kerm_chat_api::Subdomain::parse("acme")?,
            gallery: Vec::new(),
            gallery_index: 0,
            title: "anim.gif".to_owned(),
            subtitle: String::new(),
            content: MediaPreviewContent::Loading,
            open_file: None,
            open_url: None,
            text_cache: crate::state::MediaPreviewTextCache::default(),
        }));
        reduce(
            &mut state,
            Action::Media(MediaAction::PreviewLoaded {
                request_id: 1,
                content,
            }),
        );
        assert!(!state.needs_tick());
        assert_eq!(preview_frame_idx(&state), Some(0));

        let mut timer = PreviewFrameTimer::default();
        // Frame 0 (50ms) advances to frame 1; Frame 1 (100ms) wraps back to frame 0.
        wait_frame_step(&mut timer, &mut state, (1, 0, Duration::from_millis(50))).await?;
        assert_eq!(preview_frame_idx(&state), Some(1));
        wait_frame_step(&mut timer, &mut state, (1, 1, Duration::from_millis(100))).await?;
        assert_eq!(preview_frame_idx(&state), Some(0));
        Ok(())
    }
}
