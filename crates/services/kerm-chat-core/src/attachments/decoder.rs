//! Pure-Rust PNG, JPEG, animated GIF, and static/animated `WebP` decoder producing
//! [`kerm_app::RgbaFrame`]s.

mod gif;

use std::{io::Cursor, time::Duration};

use kerm_app::RgbaFrame;
use thiserror::Error;
use zune_png::zune_core::{colorspace::ColorSpace, result::DecodingResult};

/// Locale-agnostic image decoding error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ImageDecodeError {
    /// Image format or colorspace is not supported.
    #[error("unsupported image format")]
    Unsupported,
    /// Image bytes were malformed or exceeded safety limits.
    #[error("image decode failed")]
    Failed,
}

/// Single decoded preview image frame paired with its playback display duration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImageFrame {
    /// Decoded RGBA8 pixel buffer.
    pub frame: RgbaFrame,
    /// Display duration for animated playback.
    pub delay: Duration,
}

/// Default animated frame display duration when a frame omits or sets a tiny (`<= 10ms`) delay.
const DEFAULT_FRAME_DELAY: Duration = Duration::from_millis(100);

/// Maximum animated frames decoded into memory for preview playback (GIF and `WebP`).
const MAX_ANIMATED_FRAMES: usize = 60;

/// Maximum image dimension (width or height) accepted for decoding to guard memory.
const MAX_IMAGE_DIM: u32 = 8192;

/// Maximum total decoded RGBA8 pixel buffer budget across all frames (64 `MiB`).
const MAX_TOTAL_RGBA_BYTES: usize = 64 * 1024 * 1024;

/// Decodes PNG, JPEG, animated GIF, or static/animated `WebP` bytes into one or more
/// [`DecodedImageFrame`]s.
///
/// # Errors
///
/// Returns [`ImageDecodeError::Unsupported`] for unknown formats/colorspaces or
/// [`ImageDecodeError::Failed`] if decoding fails or exceeds safety limits.
pub fn decode_image_frames(bytes: &[u8]) -> Result<Vec<DecodedImageFrame>, ImageDecodeError> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes).map(|frame| vec![static_frame(frame)])
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes).map(|frame| vec![static_frame(frame)])
    } else if bytes.starts_with(b"GIF8") {
        gif::decode_gif(bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes)
    } else {
        Err(ImageDecodeError::Unsupported)
    }
}

const fn static_frame(frame: RgbaFrame) -> DecodedImageFrame {
    DecodedImageFrame {
        frame,
        delay: DEFAULT_FRAME_DELAY,
    }
}

fn decode_png(bytes: &[u8]) -> Result<RgbaFrame, ImageDecodeError> {
    let mut decoder = zune_png::PngDecoder::new(Cursor::new(bytes));
    decoder.decode_headers().map_err(|err| {
        tracing::debug!(error = %err, "PNG header decode failed");
        ImageDecodeError::Failed
    })?;
    let (w, h) = decoder.dimensions().ok_or(ImageDecodeError::Failed)?;
    let (width, height) = validate_dims(w, h)?;
    let _ = checked_rgba_bytes(width, height)?;
    let result = decoder.decode().map_err(|err| {
        tracing::debug!(error = %err, "PNG pixel decode failed");
        ImageDecodeError::Failed
    })?;
    let pixels = match result {
        DecodingResult::U8(buf) => buf,
        DecodingResult::U16(buf) => buf.into_iter().map(|v| (v >> 8) as u8).collect(),
        _ => return Err(ImageDecodeError::Unsupported),
    };
    let cs = decoder.colorspace().unwrap_or(ColorSpace::RGBA);
    let rgba = to_rgba8(&pixels, cs)?;
    Ok(RgbaFrame {
        width,
        height,
        rgba,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<RgbaFrame, ImageDecodeError> {
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    decoder.decode_headers().map_err(|err| {
        tracing::debug!(error = %err, "JPEG header decode failed");
        ImageDecodeError::Failed
    })?;
    let info = decoder.info().ok_or(ImageDecodeError::Failed)?;
    let (width, height) = validate_dims(usize::from(info.width), usize::from(info.height))?;
    let _ = checked_rgba_bytes(width, height)?;
    let pixels = decoder.decode().map_err(|err| {
        tracing::debug!(error = %err, "JPEG pixel decode failed");
        ImageDecodeError::Failed
    })?;
    let cs = decoder.output_colorspace().unwrap_or(ColorSpace::RGB);
    let rgba = to_rgba8(&pixels, cs)?;
    Ok(RgbaFrame {
        width,
        height,
        rgba,
    })
}

const fn webp_frame_delay(delay_ms: u32) -> Duration {
    if delay_ms <= 10 {
        DEFAULT_FRAME_DELAY
    } else {
        Duration::from_millis(delay_ms as u64)
    }
}

fn decode_webp(bytes: &[u8]) -> Result<Vec<DecodedImageFrame>, ImageDecodeError> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|err| {
        tracing::debug!(error = %err, "WebP header decode failed");
        ImageDecodeError::Failed
    })?;
    decoder.set_memory_limit(MAX_TOTAL_RGBA_BYTES);
    let (w, h) = decoder.dimensions();
    let (width, height) = validate_dims(
        usize::try_from(w).map_err(|_| ImageDecodeError::Failed)?,
        usize::try_from(h).map_err(|_| ImageDecodeError::Failed)?,
    )?;
    let frame_bytes = checked_rgba_bytes(width, height)?;
    let out_size = decoder
        .output_buffer_size()
        .filter(|&n| n <= frame_bytes)
        .ok_or(ImageDecodeError::Failed)?;
    let cs = if decoder.has_alpha() {
        ColorSpace::RGBA
    } else {
        ColorSpace::RGB
    };
    if !decoder.is_animated() {
        let mut buf = vec![0_u8; out_size];
        decoder.read_image(&mut buf).map_err(|err| {
            tracing::debug!(error = %err, "WebP pixel decode failed");
            ImageDecodeError::Failed
        })?;
        let rgba = if cs == ColorSpace::RGBA {
            buf
        } else {
            to_rgba8(&buf, cs)?
        };
        return Ok(vec![static_frame(RgbaFrame {
            width,
            height,
            rgba,
        })]);
    }
    let max_frames = (MAX_TOTAL_RGBA_BYTES / frame_bytes).min(MAX_ANIMATED_FRAMES);
    decode_animated_webp(&mut decoder, (width, height), out_size, cs, max_frames)
}

fn decode_animated_webp(
    decoder: &mut image_webp::WebPDecoder<Cursor<&[u8]>>,
    (width, height): (u32, u32),
    out_size: usize,
    cs: ColorSpace,
    max_frames: usize,
) -> Result<Vec<DecodedImageFrame>, ImageDecodeError> {
    if max_frames == 0 {
        return Err(ImageDecodeError::Failed);
    }
    let mut buf = vec![0_u8; out_size];
    let mut frames = Vec::new();
    while frames.len() < max_frames {
        match decoder.read_frame(&mut buf) {
            Ok(delay_ms) => {
                let rgba = to_rgba8(&buf, cs)?;
                frames.push(DecodedImageFrame {
                    frame: RgbaFrame {
                        width,
                        height,
                        rgba,
                    },
                    delay: webp_frame_delay(delay_ms),
                });
            }
            Err(image_webp::DecodingError::NoMoreFrames) => break,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    decoded_frames = frames.len(),
                    "WebP frame decode failed; stopping animation decode"
                );
                break;
            }
        }
    }
    if frames.is_empty() {
        return Err(ImageDecodeError::Failed);
    }
    Ok(frames)
}

fn checked_rgba_bytes(width: u32, height: u32) -> Result<usize, ImageDecodeError> {
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(ImageDecodeError::Failed)?;
    if pixels == 0 || pixels > MAX_TOTAL_RGBA_BYTES {
        return Err(ImageDecodeError::Failed);
    }
    Ok(pixels)
}

fn validate_dims(w: usize, h: usize) -> Result<(u32, u32), ImageDecodeError> {
    let width = u32::try_from(w).unwrap_or(0);
    let height = u32::try_from(h).unwrap_or(0);
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(ImageDecodeError::Failed);
    }
    Ok((width, height))
}

fn to_rgba8(pixels: &[u8], cs: ColorSpace) -> Result<Vec<u8>, ImageDecodeError> {
    match cs {
        ColorSpace::RGBA => Ok(pixels.to_vec()),
        ColorSpace::RGB => {
            let mut out = Vec::with_capacity((pixels.len() / 3) * 4);
            for chunk in pixels.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Ok(out)
        }
        ColorSpace::Luma => {
            let mut out = Vec::with_capacity(pixels.len() * 4);
            for &g in pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            Ok(out)
        }
        ColorSpace::LumaA => {
            let mut out = Vec::with_capacity(pixels.len() * 2);
            for chunk in pixels.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            Ok(out)
        }
        _ => Err(ImageDecodeError::Unsupported),
    }
}

#[cfg(test)]
mod tests;
