//! Pure-Rust PNG, JPEG, and animated GIF decoder producing [`kerm_app::RgbaFrame`]s.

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

/// Default GIF frame display duration when a frame omits or sets a tiny (`<= 10ms`) delay.
const DEFAULT_GIF_FRAME_DELAY: Duration = Duration::from_millis(100);

/// Maximum animated GIF frames decoded into memory for preview playback.
const MAX_GIF_FRAMES: usize = 60;

/// Maximum image dimension (width or height) accepted for decoding to guard memory.
const MAX_IMAGE_DIM: u32 = 8192;

/// Maximum total decoded RGBA8 pixel buffer budget across all frames (64 `MiB`).
const MAX_TOTAL_RGBA_BYTES: usize = 64 * 1024 * 1024;

/// Decodes PNG, JPEG, or animated GIF bytes into one or more [`DecodedImageFrame`]s.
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
        decode_gif(bytes)
    } else {
        Err(ImageDecodeError::Unsupported)
    }
}

const fn static_frame(frame: RgbaFrame) -> DecodedImageFrame {
    DecodedImageFrame {
        frame,
        delay: DEFAULT_GIF_FRAME_DELAY,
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

fn decode_gif(bytes: &[u8]) -> Result<Vec<DecodedImageFrame>, ImageDecodeError> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = opts.read_info(Cursor::new(bytes)).map_err(|err| {
        tracing::debug!(error = %err, "GIF header decode failed");
        ImageDecodeError::Failed
    })?;
    let (width, height) =
        validate_dims(usize::from(decoder.width()), usize::from(decoder.height()))?;
    let frame_bytes = checked_rgba_bytes(width, height)?;
    let max_frames = (MAX_TOTAL_RGBA_BYTES / frame_bytes).min(MAX_GIF_FRAMES);
    if max_frames == 0 {
        return Err(ImageDecodeError::Failed);
    }
    let mut canvas = vec![0_u8; frame_bytes];
    let mut frames = Vec::new();
    while frames.len() < max_frames {
        match decoder.read_next_frame() {
            Ok(Some(frame)) => {
                let prev = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
                composite_gif_frame(&mut canvas, width, height, frame);
                frames.push(DecodedImageFrame {
                    frame: RgbaFrame {
                        width,
                        height,
                        rgba: canvas.clone(),
                    },
                    delay: gif_frame_delay(frame.delay),
                });
                apply_gif_disposal(&mut canvas, width, height, frame, prev);
            }
            Ok(None) => break,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    decoded_frames = frames.len(),
                    "GIF frame decode failed; stopping animation decode"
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

const fn gif_frame_delay(delay_centis: u16) -> Duration {
    if delay_centis <= 1 {
        DEFAULT_GIF_FRAME_DELAY
    } else {
        Duration::from_millis((delay_centis as u64) * 10)
    }
}

fn apply_gif_disposal(
    canvas: &mut Vec<u8>,
    cw: u32,
    ch: u32,
    frame: &gif::Frame<'_>,
    prev_canvas: Option<Vec<u8>>,
) {
    match frame.dispose {
        gif::DisposalMethod::Background => clear_gif_frame_rect(canvas, cw, ch, frame),
        gif::DisposalMethod::Previous => {
            if let Some(prev) = prev_canvas {
                *canvas = prev;
            }
        }
        gif::DisposalMethod::Any | gif::DisposalMethod::Keep => {}
    }
}

fn clear_gif_frame_rect(canvas: &mut [u8], cw: u32, ch: u32, frame: &gif::Frame<'_>) {
    let cw = cw as usize;
    let ch = ch as usize;
    let start_x = usize::from(frame.left).min(cw);
    let end_x = usize::from(frame.left)
        .saturating_add(usize::from(frame.width))
        .min(cw);
    let start_y = usize::from(frame.top).min(ch);
    let end_y = usize::from(frame.top)
        .saturating_add(usize::from(frame.height))
        .min(ch);
    for dy in start_y..end_y {
        let row_start = (dy * cw + start_x) * 4;
        let row_end = (dy * cw + end_x) * 4;
        if let Some(slice) = canvas.get_mut(row_start..row_end) {
            slice.fill(0);
        }
    }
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

fn composite_gif_frame(canvas: &mut [u8], cw: u32, ch: u32, frame: &gif::Frame<'_>) {
    let fx = usize::from(frame.left);
    let fy = usize::from(frame.top);
    let fw = usize::from(frame.width);
    let fh = usize::from(frame.height);
    let cw = cw as usize;
    let ch = ch as usize;

    for row in 0..fh {
        let dy = fy + row;
        if dy >= ch {
            continue;
        }
        for col in 0..fw {
            let dx = fx + col;
            if dx >= cw {
                continue;
            }
            let src_i = (row * fw + col) * 4;
            let dst_i = (dy * cw + dx) * 4;
            if src_i + 3 < frame.buffer.len() && dst_i + 3 < canvas.len() {
                let alpha = frame.buffer[src_i + 3];
                if alpha > 0 {
                    canvas[dst_i..dst_i + 4].copy_from_slice(&frame.buffer[src_i..src_i + 4]);
                }
            }
        }
    }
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
mod tests {
    use super::*;

    #[test]
    fn decodes_animated_gif_into_two_rgba_frames() {
        let gif_bytes: &[u8] = &[
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x04, 0x00, 0x91, 0x00, 0x00, 0xFF,
            0x40, 0xA0, 0x40, 0xE0, 0xD0, 0x20, 0x20, 0x40, 0xFF, 0xFF, 0xFF, 0x21, 0xFF, 0x0B,
            0x4E, 0x45, 0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2E, 0x30, 0x03, 0x01, 0x00,
            0x00, 0x00, 0x21, 0xF9, 0x04, 0x04, 0x28, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00,
            0x00, 0x04, 0x00, 0x04, 0x00, 0x00, 0x02, 0x04, 0x84, 0x8F, 0xA9, 0x0B, 0x00, 0x21,
            0xF9, 0x04, 0x04, 0x28, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
            0x04, 0x00, 0x00, 0x02, 0x04, 0x8C, 0x8F, 0xA9, 0x0B, 0x00, 0x3B,
        ];
        let frames = decode_image_frames(gif_bytes);
        assert!(frames.is_ok());
        if let Ok(frames) = frames {
            assert_eq!(frames.len(), 2);
            assert_eq!(frames[0].frame.width, 4);
            assert_eq!(frames[0].frame.height, 4);
            assert_eq!(frames[0].frame.rgba.len(), 4 * 4 * 4);
        }
    }

    #[test]
    fn decodes_minimal_png_and_jpeg_and_rejects_invalid_magic() {
        // 1x1 red RGBA PNG
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let png = decode_image_frames(png_bytes);
        assert!(png.is_ok(), "png failed: {png:?}");
        if let Ok(frames) = png {
            assert_eq!(frames.len(), 1);
            assert_eq!((frames[0].frame.width, frames[0].frame.height), (1, 1));
            assert_eq!(frames[0].frame.rgba, vec![255, 0, 0, 255]);
        }

        // Minimal valid 1x1 baseline JPEG
        let jpeg_bytes: &[u8] = &[
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x01,
            0x00, 0x48, 0x00, 0x48, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02,
            0x03, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05,
            0x05, 0x04, 0x04, 0x05, 0x0A, 0x07, 0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C, 0x0C, 0x0B,
            0x0A, 0x0B, 0x0B, 0x0D, 0x0E, 0x12, 0x10, 0x0D, 0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10,
            0x16, 0x10, 0x11, 0x13, 0x14, 0x15, 0x15, 0x15, 0x0C, 0x0F, 0x17, 0x18, 0x16, 0x14,
            0x18, 0x12, 0x14, 0x15, 0x14, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01,
            0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0xFF, 0xC4,
            0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00,
            0x3F, 0x00, 0x7F, 0xFF, 0xD9,
        ];
        let jpeg = decode_image_frames(jpeg_bytes);
        assert!(jpeg.is_ok(), "jpeg failed: {jpeg:?}");
        if let Ok(frames) = jpeg {
            assert_eq!(frames.len(), 1);
            assert_eq!((frames[0].frame.width, frames[0].frame.height), (1, 1));
            assert_eq!(frames[0].frame.rgba.len(), 4);
        }

        assert!(decode_image_frames(b"not an image").is_err());
    }

    #[test]
    fn converts_colorspaces_and_rejects_oversized_rgba_budget() {
        assert_eq!(
            to_rgba8(&[10, 20, 30], ColorSpace::RGB),
            Ok(vec![10, 20, 30, 255])
        );
        assert_eq!(to_rgba8(&[42], ColorSpace::Luma), Ok(vec![42, 42, 42, 255]));
        assert_eq!(
            to_rgba8(&[42, 128], ColorSpace::LumaA),
            Ok(vec![42, 42, 42, 128])
        );

        // 8192 x 8192 x 4 = 256 MiB > MAX_TOTAL_RGBA_BYTES (64 MiB)
        assert!(checked_rgba_bytes(8192, 8192).is_err());
        assert!(validate_dims(0, 10).is_err());
        assert!(validate_dims(usize::try_from(MAX_IMAGE_DIM).unwrap_or(8192) + 1, 1).is_err());
    }

    #[test]
    fn decodes_gif_disposal_background_and_previous_without_trails()
    -> Result<(), Box<dyn std::error::Error>> {
        // 3x1 transparent GIF: palette 0=transparent, 1=red, 2=green, 3=blue.
        let palette: &[u8] = &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut buf = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut buf, 3, 1, palette)?;
            encoder.set_repeat(gif::Repeat::Infinite)?;

            // Frame 0 (full 3x1): red at (0,0), kept across subsequent frames.
            let mut f0 = gif::Frame::from_indexed_pixels(3, 1, vec![1, 0, 0], Some(0));
            f0.dispose = gif::DisposalMethod::Keep;
            f0.delay = 15;
            encoder.write_frame(&f0)?;

            // Frame 1 (sub-rect left=1, width=1): green at (1,0), disposed to Background.
            // Must clear ONLY (1,0) on the next frame while keeping (0,0) red intact.
            let mut f1 = gif::Frame::from_indexed_pixels(1, 1, vec![2], Some(0));
            f1.left = 1;
            f1.dispose = gif::DisposalMethod::Background;
            f1.delay = 45;
            encoder.write_frame(&f1)?;

            // Frame 2 (sub-rect left=2, width=1): blue at (2,0), disposed to Previous.
            let mut f2 = gif::Frame::from_indexed_pixels(1, 1, vec![3], Some(0));
            f2.left = 2;
            f2.dispose = gif::DisposalMethod::Previous;
            f2.delay = 15;
            encoder.write_frame(&f2)?;

            // Frame 3 (full 3x1, all transparent): (2,0) must revert to transparent via Previous.
            let mut f3 = gif::Frame::from_indexed_pixels(3, 1, vec![0, 0, 0], Some(0));
            f3.dispose = gif::DisposalMethod::Keep;
            f3.delay = 15;
            encoder.write_frame(&f3)?;
        }

        let frames = decode_image_frames(&buf)?;
        assert_eq!(frames.len(), 4);

        // Frame 0: (0,0) is red, delay = 150ms.
        assert_eq!(&frames[0].frame.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(frames[0].delay, Duration::from_millis(150));
        // Frame 1: (0,0) kept red, (1,0) painted green, delay = 450ms.
        assert_eq!(
            &frames[1].frame.rgba[0..8],
            &[255, 0, 0, 255, 0, 255, 0, 255]
        );
        assert_eq!(frames[1].delay, Duration::from_millis(450));
        // Frame 2: (0,0) preserved outside sub-rect, (1,0) cleared by Background, (2,0) is blue.
        assert_eq!(
            &frames[2].frame.rgba[0..12],
            &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 255]
        );
        // Frame 3: (2,0) restored to transparent by Previous disposal; (0,0) still red.
        assert_eq!(
            &frames[3].frame.rgba[0..12],
            &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        Ok(())
    }
}
