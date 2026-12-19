//! Deterministic smooth motion-crop animation for loopback demo Halfblocks video.

use kerm_tui::RgbaFrame;

/// Target width of animated demo frames cropped from overscan portraits.
pub(super) const ANIMATED_WIDTH: u32 = 160;
/// Target height of animated demo frames cropped from overscan portraits.
pub(super) const ANIMATED_HEIGHT: u32 = 90;

/// Period in ticks (1 hour at 10 Hz) before wrapping animation time to preserve `f32` precision.
const TIME_WRAP_TICKS: u64 = 36_000;

/// Crops a deterministic `160×90` animated viewport from `source` at `tick` (10 Hz).
///
/// Uses smooth low-frequency horizontal sway and vertical breathing across the available
/// overscan margin (`source.width - 160` by `source.height - 90`). Smaller frames (or
/// malformed buffers) are returned unchanged.
pub(super) fn crop_animated_frame(source: &RgbaFrame, tick: u64) -> RgbaFrame {
    let src_w = source.width as usize;
    let src_h = source.height as usize;
    let expected_len = src_w.saturating_mul(src_h).saturating_mul(4);
    if source.width < ANIMATED_WIDTH
        || source.height < ANIMATED_HEIGHT
        || source.rgba.len() < expected_len
    {
        return source.clone();
    }

    let max_x = source.width - ANIMATED_WIDTH;
    let max_y = source.height - ANIMATED_HEIGHT;
    let (x0, y0) = motion_crop_origin(max_x, max_y, tick);

    let dst_w = ANIMATED_WIDTH as usize;
    let dst_h = ANIMATED_HEIGHT as usize;
    let row_bytes = dst_w * 4;
    let src_stride = src_w * 4;
    let x_byte = (x0 as usize) * 4;
    let y_start = y0 as usize;

    let mut rgba = Vec::with_capacity(row_bytes * dst_h);
    for row in 0..dst_h {
        let start = (y_start + row) * src_stride + x_byte;
        let end = start + row_bytes;
        if let Some(slice) = source.rgba.get(start..end) {
            rgba.extend_from_slice(slice);
        }
    }

    RgbaFrame {
        width: ANIMATED_WIDTH,
        height: ANIMATED_HEIGHT,
        rgba,
    }
}

/// Computes smooth organic sway (X) and breathing (Y) crop origins inside `0..=max_x`, `0..=max_y`.
fn motion_crop_origin(max_x: u32, max_y: u32, tick: u64) -> (u32, u32) {
    let wrapped = u32::try_from(tick % TIME_WRAP_TICKS).unwrap_or(0);
    #[expect(
        clippy::cast_precision_loss,
        reason = "wrapped tick is < 36_000, exact in f32 mantissa"
    )]
    let t = (wrapped as f32) * 0.1;

    let sway = 0.38_f32
        .mul_add(
            (t * 0.65).sin(),
            0.12_f32.mul_add(t.mul_add(1.45, 0.7).cos(), 0.5),
        )
        .clamp(0.0, 1.0);
    let breath = 0.36_f32
        .mul_add(
            t.mul_add(0.90, 0.4).sin(),
            0.14_f32.mul_add((t * 1.85).cos(), 0.5),
        )
        .clamp(0.0, 1.0);

    (scale_offset(sway, max_x), scale_offset(breath, max_y))
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "normalized factor is clamped to 0.0..=1.0 and overscan margins are small u32s"
)]
fn scale_offset(norm: f32, max_offset: u32) -> u32 {
    let clamped = norm.clamp(0.0, 1.0);
    let scaled = (clamped * (max_offset as f32)).round() as u32;
    scaled.min(max_offset)
}
