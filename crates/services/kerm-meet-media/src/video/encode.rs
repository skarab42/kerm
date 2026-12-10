//! Pure-Rust VP8 encoder (`vp8-encoder`) and BT.601 studio-swing RGBA8→I420 conversion.

use vp8_encoder::{Encoder, EncoderConfig, Picture};

use super::{MAX_VIDEO_HEIGHT, MAX_VIDEO_WIDTH};
use crate::error::MeetMediaError;

/// Default outbound webcam encode frame rate (20 FPS).
pub const DEFAULT_ENCODE_FPS: u32 = 20;

/// Default outbound webcam encode target bitrate (1.2 Mbps for 540p `WebRTC`).
pub const DEFAULT_ENCODE_BITRATE_BPS: u32 = 1_200_000;

/// Periodic keyframe interval in frames (~10 seconds at 20 FPS; PLI/FIR still triggers immediately).
const DEFAULT_KEYFRAME_INTERVAL_FRAMES: u32 = 200;

/// Stateful pure-Rust VP8 encoder supporting dynamic resolution changes and on-demand keyframes.
pub struct Vp8VideoEncoder {
    encoder: Option<Encoder>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_bps: u32,
    pending_keyframe: bool,
}

impl std::fmt::Debug for Vp8VideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vp8VideoEncoder")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("fps", &self.fps)
            .field("bitrate_bps", &self.bitrate_bps)
            .field("pending_keyframe", &self.pending_keyframe)
            .finish_non_exhaustive()
    }
}

impl Default for Vp8VideoEncoder {
    fn default() -> Self {
        Self::new(DEFAULT_ENCODE_FPS, DEFAULT_ENCODE_BITRATE_BPS)
    }
}

impl Vp8VideoEncoder {
    /// Creates a lazy VP8 encoder configured for `fps` and `bitrate_bps`.
    #[must_use]
    pub const fn new(fps: u32, bitrate_bps: u32) -> Self {
        Self {
            encoder: None,
            width: 0,
            height: 0,
            fps: if fps == 0 { DEFAULT_ENCODE_FPS } else { fps },
            bitrate_bps: if bitrate_bps == 0 {
                DEFAULT_ENCODE_BITRATE_BPS
            } else {
                bitrate_bps
            },
            pending_keyframe: true,
        }
    }

    /// Requests that the next encoded frame be a VP8 keyframe (e.g. in response to RTCP PLI).
    pub fn request_keyframe(&mut self) {
        self.pending_keyframe = true;
        if let Some(enc) = self.encoder.as_mut() {
            enc.request_keyframe();
        }
    }

    /// Encodes one packed RGBA8 frame into raw RFC 6386 VP8 bytes.
    ///
    /// Returns `Ok(None)` when encoder rate control skips a frame.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if dimensions are invalid or VP8 encoding fails.
    pub fn encode_rgba(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        force_keyframe: bool,
    ) -> Result<Option<Vec<u8>>, MeetMediaError> {
        let i420 = rgba_to_i420(rgba, width, height).ok_or_else(|| {
            MeetMediaError::Codec(format!("invalid RGBA frame dimensions {width}x{height}"))
        })?;
        self.ensure_encoder(width, height)?;
        let picture = Picture::from_i420(&i420, width, height)
            .ok_or_else(|| MeetMediaError::Codec("failed to build I420 picture".to_owned()))?;

        let force = force_keyframe || self.pending_keyframe;
        self.pending_keyframe = false;

        let Some(enc) = self.encoder.as_mut() else {
            return Err(MeetMediaError::Codec(
                "VP8 encoder uninitialized".to_owned(),
            ));
        };
        let encoded = enc
            .encode(&picture, force)
            .map_err(|err| MeetMediaError::Codec(format!("VP8 encode failed: {err}")))?;
        Ok(encoded.map(|frame| frame.data))
    }

    fn ensure_encoder(&mut self, width: u32, height: u32) -> Result<(), MeetMediaError> {
        if self.encoder.is_some() && self.width == width && self.height == height {
            return Ok(());
        }
        let cfg = EncoderConfig::new(width, height, self.fps, self.bitrate_bps)
            .with_keyframe_interval(Some(DEFAULT_KEYFRAME_INTERVAL_FRAMES));
        let enc = Encoder::new(cfg)
            .map_err(|err| MeetMediaError::Codec(format!("VP8 encoder init failed: {err}")))?;
        self.encoder = Some(enc);
        self.width = width;
        self.height = height;
        self.pending_keyframe = true;
        Ok(())
    }
}

/// Converts packed row-major RGBA8 pixels into planar BT.601 studio-swing I420 bytes.
///
/// Requires even `width >= 2` and `height >= 2` bounded by [`MAX_VIDEO_WIDTH`] × [`MAX_VIDEO_HEIGHT`].
#[must_use]
pub fn rgba_to_i420(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    if !valid_even_dims(width, height) {
        return None;
    }
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }

    let y_len = w.checked_mul(h)?;
    let uv_w = w / 2;
    let uv_len = uv_w.checked_mul(h / 2)?;
    let mut out = vec![0_u8; y_len.checked_add(uv_len.checked_mul(2)?)?];
    let (y_plane, uv_planes) = out.split_at_mut(y_len);
    let (u_plane, v_plane) = uv_planes.split_at_mut(uv_len);

    fill_y_plane(rgba, w, h, y_plane);
    fill_uv_planes(rgba, w, h, u_plane, v_plane);
    Some(out)
}

const fn valid_even_dims(width: u32, height: u32) -> bool {
    width >= 2
        && height >= 2
        && width <= MAX_VIDEO_WIDTH
        && height <= MAX_VIDEO_HEIGHT
        && width.is_multiple_of(2)
        && height.is_multiple_of(2)
}

fn fill_y_plane(rgba: &[u8], width: usize, height: usize, y_plane: &mut [u8]) {
    for row in 0..height {
        let row_px = row * width;
        for col in 0..width {
            let idx = (row_px + col) * 4;
            let (r, g, b) = (
                i32::from(rgba[idx]),
                i32::from(rgba[idx + 1]),
                i32::from(rgba[idx + 2]),
            );
            y_plane[row_px + col] = rgb_to_y_bt601(r, g, b);
        }
    }
}

fn fill_uv_planes(
    rgba: &[u8],
    width: usize,
    height: usize,
    u_plane: &mut [u8],
    v_plane: &mut [u8],
) {
    let uv_w = width / 2;
    for row in (0..height).step_by(2) {
        let uv_row = (row / 2) * uv_w;
        for col in (0..width).step_by(2) {
            let (red, green, blue) = avg_2x2_rgb(rgba, width, row, col);
            let (cb, cr) = rgb_to_uv_bt601(red, green, blue);
            u_plane[uv_row + col / 2] = cb;
            v_plane[uv_row + col / 2] = cr;
        }
    }
}

fn avg_2x2_rgb(rgba: &[u8], width: usize, row: usize, col: usize) -> (i32, i32, i32) {
    let offsets = [
        (row * width + col) * 4,
        (row * width + col + 1) * 4,
        ((row + 1) * width + col) * 4,
        ((row + 1) * width + col + 1) * 4,
    ];
    let (mut r, mut g, mut b) = (0_i32, 0_i32, 0_i32);
    for off in offsets {
        r += i32::from(rgba[off]);
        g += i32::from(rgba[off + 1]);
        b += i32::from(rgba[off + 2]);
    }
    ((r + 2) >> 2, (g + 2) >> 2, (b + 2) >> 2)
}

#[inline]
fn rgb_to_y_bt601(r: i32, g: i32, b: i32) -> u8 {
    let y = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(16, 235);
    u8::try_from(y).unwrap_or(16)
}

#[inline]
fn rgb_to_uv_bt601(red: i32, green: i32, blue: i32) -> (u8, u8) {
    let cb = (((-38 * red - 74 * green + 112 * blue + 128) >> 8) + 128).clamp(16, 240);
    let cr = (((112 * red - 94 * green - 18 * blue + 128) >> 8) + 128).clamp(16, 240);
    (
        u8::try_from(cb).unwrap_or(128),
        u8::try_from(cr).unwrap_or(128),
    )
}

#[cfg(test)]
mod tests {
    use vp8_decoder::Decoder;

    use super::{Vp8VideoEncoder, rgba_to_i420};
    use crate::video::i420_to_rgba;

    #[test]
    fn converts_rgba_to_bt601_i420_and_rejects_odd_or_invalid_dims() {
        assert_eq!(rgba_to_i420(&[0; 12], 3, 1), None);
        assert_eq!(rgba_to_i420(&[0; 8], 2, 2), None);

        let white = [255_u8; 16];
        let Some(i420) = rgba_to_i420(&white, 2, 2) else {
            assert!(rgba_to_i420(&white, 2, 2).is_some());
            return;
        };
        assert_eq!(&i420[..4], &[235, 235, 235, 235]);
        assert_eq!(&i420[4..], &[128, 128]);

        let black = [0_u8, 0, 0, 255].repeat(4);
        let Some(i420_b) = rgba_to_i420(&black, 2, 2) else {
            assert!(rgba_to_i420(&black, 2, 2).is_some());
            return;
        };
        assert_eq!(&i420_b[..4], &[16, 16, 16, 16]);
        assert_eq!(&i420_b[4..], &[128, 128]);
    }

    #[test]
    fn preserves_bt601_chroma_for_pure_red_through_vp8_roundtrip()
    -> Result<(), Box<dyn std::error::Error>> {
        let red_2x2 = [255_u8, 0, 0, 255].repeat(4);
        let i420 = rgba_to_i420(&red_2x2, 2, 2).ok_or("expected I420 for pure red")?;
        let (cb, cr) = (i420[4], i420[5]);
        assert!(cb < 110, "expected BT.601 Cb < 110 for pure red, got {cb}");
        assert!(cr > 200, "expected BT.601 Cr > 200 for pure red, got {cr}");

        let (width, height) = (64_u32, 64_u32);
        let red_frame = [255_u8, 0, 0, 255].repeat((width * height) as usize);
        let mut enc = Vp8VideoEncoder::default();
        let mut dec = Decoder::new();
        let kf = enc
            .encode_rgba(&red_frame, width, height, true)?
            .ok_or("expected VP8 keyframe for red frame")?;
        let pic = dec.decode(&kf)?.ok_or("expected decoded red picture")?;
        let decoded = i420_to_rgba(&pic).ok_or("i420_to_rgba")?;
        let center = ((height / 2 * width + width / 2) * 4) as usize;
        let (red, green, blue, alpha) = (
            decoded[center],
            decoded[center + 1],
            decoded[center + 2],
            decoded[center + 3],
        );
        assert!(
            red > 180 && green < 60 && blue < 60 && alpha == 255,
            "expected dominant red after VP8 roundtrip, got RGBA({red}, {green}, {blue}, {alpha})"
        );
        Ok(())
    }

    #[test]
    fn encodes_vp8_and_decodes_roundtrip_with_forced_keyframe_and_resize()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut enc = Vp8VideoEncoder::default();
        let mut dec = Decoder::new();

        // Build a 64x64 color gradient RGBA frame
        let (w, h) = (64_u32, 64_u32);
        let mut rgba = vec![0_u8; (w * h * 4) as usize];
        for row in 0..h {
            for col in 0..w {
                let idx = ((row * w + col) * 4) as usize;
                rgba[idx] = u8::try_from((col * 4).min(255)).unwrap_or(0);
                rgba[idx + 1] = u8::try_from((row * 4).min(255)).unwrap_or(0);
                rgba[idx + 2] = 128;
                rgba[idx + 3] = 255;
            }
        }

        // First frame must be a keyframe (bit 0 of byte 0 == 0)
        let kf = enc
            .encode_rgba(&rgba, w, h, false)?
            .ok_or("first frame should not be skipped")?;
        assert_eq!(kf[0] & 0x01, 0, "first frame must be VP8 keyframe");
        let pic = dec.decode(&kf)?.ok_or("decoded keyframe picture")?;
        assert_eq!((pic.width, pic.height), (w, h));
        let decoded_rgba = i420_to_rgba(&pic).ok_or("i420_to_rgba")?;
        assert_eq!(decoded_rgba.len(), rgba.len());

        // Second frame should encode; requesting keyframe forces a keyframe on the third
        let second = enc
            .encode_rgba(&rgba, w, h, false)?
            .ok_or("second frame should encode")?;
        assert!(dec.decode(&second)?.is_some());

        enc.request_keyframe();
        let third = enc
            .encode_rgba(&rgba, w, h, false)?
            .ok_or("requested keyframe should encode")?;
        assert_eq!(third[0] & 0x01, 0, "requested frame must be VP8 keyframe");

        // Dynamic resolution change re-initializes encoder cleanly
        let small = [100_u8, 150, 200, 255].repeat(32 * 32);
        let resized = enc
            .encode_rgba(&small, 32, 32, false)?
            .ok_or("resized frame should encode")?;
        assert_eq!(resized[0] & 0x01, 0, "resized frame must be VP8 keyframe");
        let pic_small = dec.decode(&resized)?.ok_or("decoded resized picture")?;
        assert_eq!((pic_small.width, pic_small.height), (32, 32));
        Ok(())
    }
}
