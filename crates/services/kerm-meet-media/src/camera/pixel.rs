//! Pure-Rust webcam frame decoding (MJPEG via `zune-jpeg`, YUYV, NV12, RGB/BGR, Gray) and SIMD downscaling (`fast_image_resize`).

use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use nokhwa::utils::FrameFormat;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

use crate::video::yuv_to_rgb_bt601;

/// Decodes a raw camera buffer into packed RGBA8 pixels (`width * height * 4`).
#[must_use]
pub(super) fn decode_buffer_to_rgba(
    raw: &[u8],
    width: u32,
    height: u32,
    format: FrameFormat,
) -> Option<(u32, u32, Vec<u8>)> {
    if raw.is_empty() || width == 0 || height == 0 {
        return None;
    }
    match format {
        FrameFormat::MJPEG => decode_mjpeg_to_rgba(raw),
        FrameFormat::YUYV => yuyv_to_rgba(raw, width, height).map(|b| (width, height, b)),
        FrameFormat::NV12 => nv12_to_rgba(raw, width, height).map(|b| (width, height, b)),
        FrameFormat::RAWRGB => rgb24_to_rgba(raw, width, height, false).map(|b| (width, height, b)),
        FrameFormat::RAWBGR => rgb24_to_rgba(raw, width, height, true).map(|b| (width, height, b)),
        FrameFormat::GRAY => gray_to_rgba(raw, width, height).map(|b| (width, height, b)),
    }
}

/// Downscales packed RGBA8 to fit within `max_w × max_h` with even dimensions (`>= 2`) for I420/VP8.
#[must_use]
pub fn downscale_rgba_even(
    rgba: &[u8],
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut resizer = Resizer::new();
    downscale_rgba_even_with(&mut resizer, rgba, (width, height), (max_w, max_h))
}

/// Downscales packed RGBA8 using a caller-owned SIMD [`Resizer`] (reusing scratch buffers across frames).
#[must_use]
pub(super) fn downscale_rgba_even_with(
    resizer: &mut Resizer,
    rgba: &[u8],
    (width, height): (u32, u32),
    (max_w, max_h): (u32, u32),
) -> Option<(u32, u32, Vec<u8>)> {
    let src_w = usize::try_from(width).ok()?;
    let src_h = usize::try_from(height).ok()?;
    if src_w < 2 || src_h < 2 || max_w < 2 || max_h < 2 {
        return None;
    }
    if rgba.len() != src_w.checked_mul(src_h)?.checked_mul(4)? {
        return None;
    }
    let (target_w, target_h) = compute_even_target_dims(width, height, max_w, max_h);
    if target_w == width && target_h == height {
        return Some((width, height, rgba.to_vec()));
    }
    let src = ImageRef::new(width, height, rgba, PixelType::U8x4).ok()?;
    let mut dst = Image::new(target_w, target_h, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Hamming));
    resizer.resize(&src, &mut dst, Some(&options)).ok()?;
    Some((target_w, target_h, dst.into_vec()))
}

fn compute_even_target_dims(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (scaled_w, scaled_h) = if width <= max_w && height <= max_h {
        (width, height)
    } else if u64::from(width) * u64::from(max_h) >= u64::from(height) * u64::from(max_w) {
        let h = u32::try_from((u64::from(height) * u64::from(max_w)) / u64::from(width))
            .unwrap_or(max_h);
        (max_w, h)
    } else {
        let w = u32::try_from((u64::from(width) * u64::from(max_h)) / u64::from(height))
            .unwrap_or(max_w);
        (w, max_h)
    };
    let even_w = (scaled_w & !1).max(2);
    let even_h = (scaled_h & !1).max(2);
    (even_w, even_h)
}

fn decode_mjpeg_to_rgba(raw: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(raw), options);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    let px = usize::from(info.width).checked_mul(usize::from(info.height))?;
    if pixels.len() == px.checked_mul(4)? {
        Some((width, height, pixels))
    } else if pixels.len() == px.checked_mul(3)? {
        let rgba = rgb24_to_rgba(&pixels, width, height, false)?;
        Some((width, height, rgba))
    } else if pixels.len() == px {
        let rgba = gray_to_rgba(&pixels, width, height)?;
        Some((width, height, rgba))
    } else {
        None
    }
}

fn rgb24_to_rgba(raw: &[u8], width: u32, height: u32, bgr: bool) -> Option<Vec<u8>> {
    let px = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    if raw.len() < px.checked_mul(3)? {
        return None;
    }
    let mut out = Vec::with_capacity(px.checked_mul(4)?);
    for chunk in raw[..px * 3].as_chunks::<3>().0 {
        if bgr {
            out.extend_from_slice(&[chunk[2], chunk[1], chunk[0], 255]);
        } else {
            out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
        }
    }
    Some(out)
}

fn gray_to_rgba(raw: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let px = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    if raw.len() < px {
        return None;
    }
    let mut out = Vec::with_capacity(px.checked_mul(4)?);
    for &luma in &raw[..px] {
        out.extend_from_slice(&[luma, luma, luma, 255]);
    }
    Some(out)
}

fn yuyv_to_rgba(raw: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let px = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    let needed = px.checked_mul(2)?;
    if raw.len() < needed || !px.is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(px.checked_mul(4)?);
    for pair in raw[..needed].as_chunks::<4>().0 {
        let [r0, g0, b0] = yuv_to_rgb_bt601(pair[0], pair[1], pair[3]);
        let [r1, g1, b1] = yuv_to_rgb_bt601(pair[2], pair[1], pair[3]);
        out.extend_from_slice(&[r0, g0, b0, 255, r1, g1, b1, 255]);
    }
    Some(out)
}

fn nv12_to_rgba(raw: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let y_len = w.checked_mul(h)?;
    let uv_len = y_len / 2;
    if raw.len() < y_len.checked_add(uv_len)? {
        return None;
    }
    let (y_plane, uv_plane) = (&raw[..y_len], &raw[y_len..y_len + uv_len]);
    let mut out = vec![0_u8; y_len.checked_mul(4)?];
    for row in 0..h {
        let uv_row = (row / 2) * w;
        for col in 0..w {
            let luma = y_plane[row * w + col];
            let uv_idx = uv_row + (col & !1);
            let cb = *uv_plane.get(uv_idx)?;
            let cr = *uv_plane.get(uv_idx + 1)?;
            let [red, green, blue] = yuv_to_rgb_bt601(luma, cb, cr);
            let dst = (row * w + col) * 4;
            out[dst..dst + 4].copy_from_slice(&[red, green, blue, 255]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use nokhwa::utils::FrameFormat;

    use super::{decode_buffer_to_rgba, downscale_rgba_even};

    #[test]
    fn downscales_to_even_dimensions_preserving_aspect_ratio() {
        let rgba = [10_u8, 20, 30, 255].repeat(1280 * 720);
        let scaled = downscale_rgba_even(&rgba, 1280, 720, 640, 360);
        assert!(matches!(scaled, Some((640, 360, _))));

        // Odd source dimensions shrink to even dims when within bounds
        let odd = [50_u8, 60, 70, 255].repeat(35 * 25);
        let scaled_odd = downscale_rgba_even(&odd, 35, 25, 640, 360);
        assert!(matches!(scaled_odd, Some((34, 24, _))));

        // Invalid length is rejected
        assert_eq!(downscale_rgba_even(&[0; 10], 4, 4, 640, 360), None);
    }

    #[test]
    fn downscale_applies_filtered_resampling_instead_of_nearest_neighbor() {
        // 4x4 black/white checkerboard downscaled to 2x2 must average to mid-gray, not pure 0 or 255.
        let mut checker = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4 {
            for x in 0..4 {
                let v = if (x + y) % 2 == 0 { 0_u8 } else { 255_u8 };
                checker.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let scaled = downscale_rgba_even(&checker, 4, 4, 2, 2);
        let Some((w, h, rgba)) = scaled else {
            assert!(scaled.is_some(), "expected 4x4 checkerboard to downscale");
            return;
        };
        assert_eq!((w, h), (2, 2));
        for px in rgba.as_chunks::<4>().0 {
            assert!(
                (96..=160).contains(&px[0])
                    && (96..=160).contains(&px[1])
                    && (96..=160).contains(&px[2])
                    && px[3] == 255,
                "expected filtered mid-gray pixel, got {px:?}"
            );
        }
    }

    #[test]
    fn decodes_yuyv_nv12_rgb_bgr_and_gray_buffers() {
        // YUYV: 2x1 white pixels (Y=235, U=128, V=128)
        let yuyv = [235_u8, 128, 235, 128];
        let res = decode_buffer_to_rgba(&yuyv, 2, 1, FrameFormat::YUYV);
        assert_eq!(res, Some((2, 1, [255, 255, 255, 255].repeat(2))));

        // NV12: 2x2 black pixels (Y=16, UV=128)
        let nv12 = [16_u8, 16, 16, 16, 128, 128];
        let res = decode_buffer_to_rgba(&nv12, 2, 2, FrameFormat::NV12);
        assert_eq!(res, Some((2, 2, [0, 0, 0, 255].repeat(4))));

        // RAWBGR: 1x1 red pixel -> B=0, G=0, R=255
        let bgr = [0_u8, 0, 255];
        let res = decode_buffer_to_rgba(&bgr, 1, 1, FrameFormat::RAWBGR);
        assert_eq!(res, Some((1, 1, vec![255, 0, 0, 255])));

        // GRAY: 1x1 mid-gray
        let res = decode_buffer_to_rgba(&[120], 1, 1, FrameFormat::GRAY);
        assert_eq!(res, Some((1, 1, vec![120, 120, 120, 255])));
    }

    #[test]
    fn decodes_mjpeg_buffer_and_rejects_malformed_jpeg() {
        let jpeg = minimal_2x2_gray_jpeg();
        let decoded = decode_buffer_to_rgba(&jpeg, 2, 2, FrameFormat::MJPEG);
        let Some((w, h, rgba)) = decoded else {
            assert!(decoded.is_some(), "expected valid 2x2 MJPEG to decode");
            return;
        };
        assert_eq!((w, h), (2, 2));
        assert_eq!(rgba.len(), 2 * 2 * 4);
        for px in rgba.as_chunks::<4>().0 {
            assert!(
                (124..=132).contains(&px[0])
                    && (124..=132).contains(&px[1])
                    && (124..=132).contains(&px[2])
                    && px[3] == 255,
                "expected mid-gray RGBA pixel from neutral MJPEG, got {px:?}"
            );
        }

        // Malformed / truncated JPEG bytes must return None without panicking.
        assert_eq!(
            decode_buffer_to_rgba(&[0xFF, 0xD8, 0x00, 0x01, 0x02], 2, 2, FrameFormat::MJPEG),
            None
        );
        assert_eq!(
            decode_buffer_to_rgba(&[0x00; 16], 2, 2, FrameFormat::MJPEG),
            None
        );
    }

    /// Builds a minimal deterministic 2x2 3-component baseline JPEG (Y=128, Cb=128, Cr=128).
    fn minimal_2x2_gray_jpeg() -> Vec<u8> {
        let mut out = Vec::with_capacity(144);
        // SOI
        out.extend_from_slice(&[0xFF, 0xD8]);
        // DQT: table 0, 8-bit precision, all quantization weights = 1
        out.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]);
        out.extend_from_slice(&[0x01; 64]);
        // SOF0: 8-bit, 2x2, 3 components (Y=1, Cb=2, Cr=3, 1x1 sampling, quant table 0)
        out.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x02, 0x00, 0x02, 0x03, 0x01, 0x11, 0x00, 0x02,
            0x11, 0x00, 0x03, 0x11, 0x00,
        ]);
        // DHT DC table 0: 1 code of length 1 -> symbol 0x00 (DC diff = 0)
        out.extend_from_slice(&[
            0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);
        // DHT AC table 0: 1 code of length 1 -> symbol 0x00 (EOB)
        out.extend_from_slice(&[
            0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);
        // SOS: 3 components all using DC/AC table 0, Ss=0, Se=63, Ah/Al=0
        out.extend_from_slice(&[
            0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x00, 0x3F, 0x00,
        ]);
        // 1 MCU = 3 blocks * (DC=0 [bit 0] + AC=EOB [bit 0]) = 6 zero bits + 2 pad 1-bits = 0x03
        out.push(0x03);
        // EOI
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }
}
