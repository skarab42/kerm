use std::time::Duration;

use image_webp::{ColorType, WebPEncoder};
use zune_png::zune_core::colorspace::ColorSpace;

use super::{
    DEFAULT_FRAME_DELAY, ImageDecodeError, MAX_IMAGE_DIM, checked_rgba_bytes, decode_image_frames,
    to_rgba8, validate_dims, webp_frame_delay,
};

#[test]
fn decodes_animated_gif_into_two_rgba_frames() {
    let gif_bytes: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x04, 0x00, 0x91, 0x00, 0x00, 0xFF, 0x40,
        0xA0, 0x40, 0xE0, 0xD0, 0x20, 0x20, 0x40, 0xFF, 0xFF, 0xFF, 0x21, 0xFF, 0x0B, 0x4E, 0x45,
        0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2E, 0x30, 0x03, 0x01, 0x00, 0x00, 0x00, 0x21,
        0xF9, 0x04, 0x04, 0x28, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x04,
        0x00, 0x00, 0x02, 0x04, 0x84, 0x8F, 0xA9, 0x0B, 0x00, 0x21, 0xF9, 0x04, 0x04, 0x28, 0x00,
        0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x04, 0x00, 0x00, 0x02, 0x04, 0x8C,
        0x8F, 0xA9, 0x0B, 0x00, 0x3B,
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
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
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
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x01, 0x00,
        0x48, 0x00, 0x48, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02,
        0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04,
        0x05, 0x0A, 0x07, 0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C, 0x0C, 0x0B, 0x0A, 0x0B, 0x0B, 0x0D,
        0x0E, 0x12, 0x10, 0x0D, 0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14,
        0x15, 0x15, 0x15, 0x0C, 0x0F, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xFF,
        0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00,
        0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x08, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08,
        0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x7F, 0xFF, 0xD9,
    ];
    let jpeg = decode_image_frames(jpeg_bytes);
    assert!(jpeg.is_ok(), "jpeg failed: {jpeg:?}");
    if let Ok(frames) = jpeg {
        assert_eq!(frames.len(), 1);
        assert_eq!((frames[0].frame.width, frames[0].frame.height), (1, 1));
        assert_eq!(frames[0].frame.rgba.len(), 4);
    }

    assert_eq!(
        decode_image_frames(b"not an image"),
        Err(ImageDecodeError::Unsupported)
    );
}

#[test]
fn decodes_static_rgb_and_rgba_webp_and_rejects_corrupt_webp()
-> Result<(), Box<dyn std::error::Error>> {
    // 2x1 static RGB WebP (opaque pixels expanded to RGBA8 with alpha 255).
    let mut opaque_webp = Vec::new();
    WebPEncoder::new(&mut opaque_webp).encode(&[10, 20, 30, 40, 50, 60], 2, 1, ColorType::Rgb8)?;
    let opaque_frames = decode_image_frames(&opaque_webp)?;
    assert_eq!(opaque_frames.len(), 1);
    assert_eq!(
        (opaque_frames[0].frame.width, opaque_frames[0].frame.height),
        (2, 1)
    );
    assert_eq!(
        opaque_frames[0].frame.rgba,
        vec![10, 20, 30, 255, 40, 50, 60, 255]
    );

    // 2x1 static RGBA WebP (preserves alpha channel).
    let mut alpha_webp = Vec::new();
    WebPEncoder::new(&mut alpha_webp).encode(
        &[255, 0, 0, 128, 0, 255, 0, 0],
        2,
        1,
        ColorType::Rgba8,
    )?;
    let alpha_frames = decode_image_frames(&alpha_webp)?;
    assert_eq!(alpha_frames.len(), 1);
    assert_eq!(
        (alpha_frames[0].frame.width, alpha_frames[0].frame.height),
        (2, 1)
    );
    assert_eq!(
        alpha_frames[0].frame.rgba,
        vec![255, 0, 0, 128, 0, 255, 0, 0]
    );

    // Corrupt / truncated WebP with valid RIFF+WEBP header must fail cleanly.
    assert_eq!(
        decode_image_frames(b"RIFF\x10\x00\x00\x00WEBPVP8L\x00\x00"),
        Err(ImageDecodeError::Failed)
    );

    // WebP frame delay clamping matches GIF fallback behavior.
    assert_eq!(webp_frame_delay(0), DEFAULT_FRAME_DELAY);
    assert_eq!(webp_frame_delay(10), DEFAULT_FRAME_DELAY);
    assert_eq!(webp_frame_delay(40), Duration::from_millis(40));
    Ok(())
}

fn append_riff_chunk(
    out: &mut Vec<u8>,
    fourcc: [u8; 4],
    payload: &[u8],
) -> Result<(), std::num::TryFromIntError> {
    out.extend_from_slice(&fourcc);
    out.extend_from_slice(&u32::try_from(payload.len())?.to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    Ok(())
}

fn encode_animated_webp(
    width: u32,
    height: u32,
    frames: &[(&[u8], u32)],
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut body = Vec::new();
    body.extend_from_slice(b"WEBP");

    // VP8X: alpha (0x10) | animation (0x02), followed by 24-bit (width - 1) and (height - 1).
    let mut vp8x = vec![0x12, 0, 0, 0];
    vp8x.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    vp8x.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    append_riff_chunk(&mut body, *b"VP8X", &vp8x)?;

    // ANIM: transparent background color + infinite loop count (0).
    append_riff_chunk(&mut body, *b"ANIM", &[0, 0, 0, 0, 0, 0])?;

    for &(rgba, duration_ms) in frames {
        let mut simple = Vec::new();
        WebPEncoder::new(&mut simple).encode(rgba, width, height, ColorType::Rgba8)?;
        let vp8l_chunk = simple.get(12..).ok_or("missing VP8L chunk")?;

        let mut anmf = Vec::with_capacity(16 + vp8l_chunk.len());
        anmf.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // x = 0, y = 0
        anmf.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        anmf.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        anmf.extend_from_slice(&duration_ms.to_le_bytes()[..3]);
        anmf.push(0x02); // do-not-blend (replace canvas pixels), do-not-dispose
        anmf.extend_from_slice(vp8l_chunk);
        append_riff_chunk(&mut body, *b"ANMF", &anmf)?;
    }

    let mut riff = Vec::with_capacity(8 + body.len());
    riff.extend_from_slice(b"RIFF");
    riff.extend_from_slice(&u32::try_from(body.len())?.to_le_bytes());
    riff.extend_from_slice(&body);
    Ok(riff)
}

#[test]
fn decodes_animated_webp_frames_and_clamps_short_delays() -> Result<(), Box<dyn std::error::Error>>
{
    let frame0_rgba: &[u8] = &[255, 0, 0, 255, 0, 255, 0, 128];
    let frame1_rgba: &[u8] = &[0, 0, 255, 255, 10, 20, 30, 0];
    let webp = encode_animated_webp(2, 1, &[(frame0_rgba, 5), (frame1_rgba, 45)])?;

    let decoded = decode_image_frames(&webp)?;
    assert_eq!(decoded.len(), 2);

    assert_eq!((decoded[0].frame.width, decoded[0].frame.height), (2, 1));
    assert_eq!(decoded[0].frame.rgba, frame0_rgba);
    assert_eq!(decoded[0].delay, DEFAULT_FRAME_DELAY);

    assert_eq!((decoded[1].frame.width, decoded[1].frame.height), (2, 1));
    assert_eq!(decoded[1].frame.rgba, frame1_rgba);
    assert_eq!(decoded[1].delay, Duration::from_millis(45));
    Ok(())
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
