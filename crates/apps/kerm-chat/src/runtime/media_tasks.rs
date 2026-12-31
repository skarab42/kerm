//! Asynchronous in-TUI media preview download & decoding tasks.

use std::{pin::Pin, time::Duration};

use kerm_chat_api::{ChatClient, Subdomain};
use kerm_chat_core::{
    attachments::{
        ImageDecodeError, MAX_TEXT_PREVIEW_BYTES, decode_image_frames, decode_text_preview_bytes,
    },
    loader::{
        ExternalImageClient, ExternalImageError, ExternalImageFetchContext, LoadError,
        MAX_EXTERNAL_IMAGE_BYTES, download_file, download_file_prefix, fetch_external_image,
        set_collapse_previews,
    },
};
use rust_i18n::t;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::{
    action::{Action, MediaAction, WorkspaceAction, params::SetCollapsePreviewsParams},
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

pub(super) fn spawn_set_collapse_previews(ctx: &RuntimeContext, params: SetCollapsePreviewsParams) {
    ctx.spawn_api_action(|api, env| run_set_collapse_previews(api, env, params));
}

async fn run_set_collapse_previews(
    api: ChatClient,
    env: String,
    p: SetCollapsePreviewsParams,
) -> Option<Action> {
    let err = set_collapse_previews(&api, &p.subdomain, p.user_id, p.collapsed)
        .await
        .err()?;
    if let Some(auth) = super::unauthorized_action(&err, &env, p.generation) {
        return Some(auth);
    }
    Some(Action::Workspace(
        WorkspaceAction::CollapsePreviewsUpdateFailed {
            generation: p.generation,
            previous: p.previous,
            message: crate::i18n::format_load_error(&err),
        },
    ))
}

pub(super) fn spawn_load_inline_image(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    has_image_proxy: bool,
    url: String,
) {
    let api = ctx.api.clone();
    let external_http = ctx.external_http.clone();
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let fetch_ctx = ExternalImageFetchContext {
            api: api.as_ref(),
            external_http: external_http.as_ref(),
            subdomain: &subdomain,
            has_image_proxy,
        };
        let frame = match fetch_external_image(fetch_ctx, &url, MAX_EXTERNAL_IMAGE_BYTES).await {
            Ok(bytes) => decode_inline_static_frame(bytes).await,
            Err(err) => {
                tracing::debug!(error = %err, "inline markdown image fetch failed");
                None
            }
        };
        send_action(
            &tx,
            Action::Media(MediaAction::InlineImageLoaded {
                generation,
                url,
                frame,
            }),
        )
        .await;
    });
}

async fn decode_inline_static_frame(bytes: Vec<u8>) -> Option<kerm_tui::RgbaFrame> {
    let decoded = tokio::task::spawn_blocking(move || decode_image_frames(&bytes))
        .await
        .unwrap_or_else(|err| {
            tracing::warn!(error = %err, "inline image decode task failed");
            Err(ImageDecodeError::Failed)
        });
    match decoded {
        Ok(frames) => frames.into_iter().next().map(|f| f.frame),
        Err(err) => {
            tracing::debug!(error = %err, "inline markdown image decode failed");
            None
        }
    }
}

pub(super) fn spawn_load_media_preview(
    ctx: &RuntimeContext,
    (generation, request_id, has_image_proxy): (u64, u64, bool),
    subdomain: Subdomain,
    source: PreviewSource,
) {
    let api = ctx.api.clone();
    let external_http = ctx.external_http.clone();
    let env_display = ctx.env_display();
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let action = match load_preview_content(
            api.as_ref(),
            external_http.as_ref(),
            &subdomain,
            has_image_proxy,
            source,
        )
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
    external_http: Option<&ExternalImageClient>,
    subdomain: &Subdomain,
    has_image_proxy: bool,
    source: PreviewSource,
) -> Result<MediaPreviewContent, LoadError> {
    match source {
        PreviewSource::Attachment {
            file_id,
            declared_size,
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
                let decoded = decode_text_preview_bytes(&bytes, declared_size, None);
                if decoded.is_binary {
                    return Ok(MediaPreviewContent::Error(
                        t!("media.preview_binary").into_owned(),
                    ));
                }
                return Ok(MediaPreviewContent::Text {
                    raw: decoded.text,
                    scroll: 0,
                    scroll_x: 0,
                    is_markdown,
                    truncated: decoded.truncated,
                });
            }
            Ok(decode_preview_image(bytes).await)
        }
        PreviewSource::ExternalImage { url } => {
            let ctx = ExternalImageFetchContext {
                api,
                external_http,
                subdomain,
                has_image_proxy,
            };
            match fetch_external_image(ctx, &url, MAX_EXTERNAL_IMAGE_BYTES).await {
                Ok(bytes) => Ok(decode_preview_image(bytes).await),
                Err(err) => Ok(format_external_image_error(err)),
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
        Err(err) => MediaPreviewContent::DecodeError(err),
    }
}

fn format_external_image_error(err: ExternalImageError) -> MediaPreviewContent {
    match err {
        ExternalImageError::Network => MediaPreviewContent::Error(t!("error.network").into_owned()),
        ExternalImageError::TooLarge => {
            MediaPreviewContent::Error(t!("attach.too_large").into_owned())
        }
        ExternalImageError::HttpStatus | ExternalImageError::ReadFailed => {
            MediaPreviewContent::DecodeError(ImageDecodeError::Failed)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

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
