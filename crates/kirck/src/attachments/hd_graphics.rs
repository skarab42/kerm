//! Best-effort HD terminal graphics (Sixel & Kitty Graphics Protocol) with automatic fallback.

use std::fmt::Write as _;

use ratatui::layout::Rect;

use super::RgbaFrame;

/// Active image rendering protocol selected from terminal capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphicsProtocol {
    /// Kitty Graphics Protocol (Kitty, Ghostty, `WezTerm`).
    Kitty,
    /// DEC Sixel graphics (Windows Terminal >= 1.22, Foot, xterm).
    Sixel,
    /// Universal truecolor half-block (`▀`) fallback (VS Code, Antigravity, SSH, tmux).
    Halfblocks,
}

impl GraphicsProtocol {
    /// Detects the best supported graphics protocol from environment variables without blocking.
    ///
    /// Honors `KIRCK_GRAPHICS=kitty|sixel|halfblocks` as an explicit override, and forces
    /// `Halfblocks` when `NO_COLOR` is set or inside VS Code / Antigravity xterm.js terminals.
    #[must_use]
    pub(crate) fn detect(monochrome: bool) -> Self {
        if monochrome {
            return Self::Halfblocks;
        }
        if let Ok(forced) = std::env::var("KIRCK_GRAPHICS") {
            match forced.trim().to_ascii_lowercase().as_str() {
                "kitty" => return Self::Kitty,
                "sixel" => return Self::Sixel,
                "halfblocks" | "off" | "none" => return Self::Halfblocks,
                _ => {}
            }
        }
        let term_program = std::env::var("TERM_PROGRAM")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if term_program.contains("vscode") {
            return Self::Halfblocks;
        }
        let term = std::env::var("TERM")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if std::env::var_os("KITTY_WINDOW_ID").is_some()
            || term.contains("kitty")
            || term_program.contains("wezterm")
            || term_program.contains("ghostty")
        {
            return Self::Kitty;
        }
        if std::env::var_os("WT_SESSION").is_some()
            || term.contains("sixel")
            || term.contains("foot")
        {
            return Self::Sixel;
        }
        Self::Halfblocks
    }

    /// Returns `true` when this protocol draws pixel graphics directly to stdout after `draw()`.
    #[must_use]
    pub(crate) const fn is_hd(self) -> bool {
        matches!(self, Self::Kitty | Self::Sixel)
    }
}

/// Assumed terminal cell pixel dimensions (`8×16` px is standard on Windows Terminal & Kitty).
const CELL_PX_W: u32 = 8;
const CELL_PX_H: u32 = 16;

/// Maximum pixel dimensions encoded for HD preview to keep frame transmission fast.
const MAX_HD_PX_W: u32 = 720;
const MAX_HD_PX_H: u32 = 480;

/// Encoded HD image placement ready to write directly to terminal stdout.
#[derive(Debug, Clone)]
pub(crate) struct EncodedHdImage {
    pub(crate) col: u16,
    pub(crate) row: u16,
    pub(crate) payload: String,
}

/// Encodes `frame` into a centered Sixel or Kitty escape sequence fitting inside `area`.
#[must_use]
pub(crate) fn encode_hd_image(
    protocol: GraphicsProtocol,
    frame: &RgbaFrame,
    area: Rect,
) -> Option<EncodedHdImage> {
    if !protocol.is_hd()
        || frame.width == 0
        || frame.height == 0
        || area.width == 0
        || area.height == 0
    {
        return None;
    }
    let max_px_w = (u32::from(area.width) * CELL_PX_W).min(MAX_HD_PX_W);
    let max_px_h = (u32::from(area.height) * CELL_PX_H).min(MAX_HD_PX_H);
    let (dst_w, dst_h) = fit_pixels(frame.width, frame.height, max_px_w, max_px_h);
    let cells_w = u16::try_from(dst_w.div_ceil(CELL_PX_W))
        .unwrap_or(area.width)
        .min(area.width);
    let cells_h = u16::try_from(dst_h.div_ceil(CELL_PX_H))
        .unwrap_or(area.height)
        .min(area.height);
    let col = area
        .x
        .saturating_add(area.width.saturating_sub(cells_w) / 2);
    let row = area
        .y
        .saturating_add(area.height.saturating_sub(cells_h) / 2);

    let resized = resize_rgba(frame, dst_w, dst_h);
    let payload = match protocol {
        GraphicsProtocol::Sixel => encode_sixel(&resized, dst_w, dst_h),
        GraphicsProtocol::Kitty => encode_kitty(&resized, dst_w, dst_h, cells_w, cells_h),
        GraphicsProtocol::Halfblocks => return None,
    };
    Some(EncodedHdImage { col, row, payload })
}

/// Returns the escape sequence needed to clear all Kitty images (empty for Sixel/Halfblocks).
#[must_use]
pub(crate) const fn clear_hd_sequence(protocol: GraphicsProtocol) -> &'static str {
    match protocol {
        GraphicsProtocol::Kitty => "\x1b_Ga=d,d=A,q=2\x1b\\",
        GraphicsProtocol::Sixel | GraphicsProtocol::Halfblocks => "",
    }
}

fn fit_pixels(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let sw = u64::from(src_w);
    let sh = u64::from(src_h);
    let mw = u64::from(max_w);
    let mh = u64::from(max_h);
    let (w, h) = if sw * mh >= sh * mw {
        (mw, (sh * mw / sw).max(1).min(mh))
    } else {
        ((sw * mh / sh).max(1).min(mw), mh)
    };
    (
        u32::try_from(w).unwrap_or(max_w).max(1),
        u32::try_from(h).unwrap_or(max_h).max(1),
    )
}

fn resize_rgba(frame: &RgbaFrame, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut out = vec![0_u8; (dst_w as usize) * (dst_h as usize) * 4];
    for dy in 0..dst_h {
        let sy = u32::try_from(u64::from(dy) * u64::from(frame.height) / u64::from(dst_h))
            .unwrap_or(0)
            .min(frame.height - 1);
        for dx in 0..dst_w {
            let sx = u32::try_from(u64::from(dx) * u64::from(frame.width) / u64::from(dst_w))
                .unwrap_or(0)
                .min(frame.width - 1);
            let src_i = ((sy as usize) * (frame.width as usize) + (sx as usize)) * 4;
            let dst_i = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
            if src_i + 3 < frame.rgba.len() {
                let alpha = u16::from(frame.rgba[src_i + 3]);
                let inv = 255 - alpha;
                out[dst_i] = u8::try_from((u16::from(frame.rgba[src_i]) * alpha + 24 * inv) / 255)
                    .unwrap_or(24);
                out[dst_i + 1] =
                    u8::try_from((u16::from(frame.rgba[src_i + 1]) * alpha + 24 * inv) / 255)
                        .unwrap_or(24);
                out[dst_i + 2] =
                    u8::try_from((u16::from(frame.rgba[src_i + 2]) * alpha + 32 * inv) / 255)
                        .unwrap_or(32);
                out[dst_i + 3] = 255;
            }
        }
    }
    out
}

/// Encodes RGBA8 pixels as a 252-color (6×7×6) RLE-compressed DEC Sixel stream.
fn encode_sixel(rgba: &[u8], width: u32, height: u32) -> String {
    let w = width as usize;
    let h = height as usize;
    let mut indices = vec![0_u8; w * h];
    let mut used = [false; 252];

    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate().take(w * h) {
        let idx = quantize_6x7x6(px[0], px[1], px[2]);
        indices[i] = idx;
        used[usize::from(idx)] = true;
    }

    let mut out = String::with_capacity(w * h / 2 + 1024);
    let _ = write!(out, "\x1bP0;1;0q\"1;1;{width};{height}");
    for (idx, &is_used) in used.iter().enumerate() {
        if is_used {
            let (rp, gp, bp) = palette_6x7x6_percent(idx);
            let _ = write!(out, "#{idx};2;{rp};{gp};{bp}");
        }
    }

    let mut band_buf = vec![0_u8; w];
    for band_y in (0..h).step_by(6) {
        let band_h = (h - band_y).min(6);
        let band_slice = &indices[band_y * w..(band_y + band_h) * w];
        encode_sixel_band(&mut out, band_slice, w, band_h, &mut band_buf);
        if band_y + 6 < h {
            out.push('-');
        }
    }
    out.push_str("\x1b\\");
    out
}

fn encode_sixel_band(
    out: &mut String,
    band_slice: &[u8],
    w: usize,
    band_h: usize,
    band_buf: &mut [u8],
) {
    let mut band_colors = [false; 252];
    for &c in band_slice {
        band_colors[usize::from(c)] = true;
    }
    let mut first_in_band = true;
    for (color_idx, &present) in band_colors.iter().enumerate() {
        if !present {
            continue;
        }
        if !first_in_band {
            out.push('$');
        }
        first_in_band = false;
        let _ = write!(out, "#{color_idx}");
        let target = u8::try_from(color_idx).unwrap_or(0);
        fill_sixel_band(band_slice, w, band_h, target, band_buf);
        push_sixel_rle(out, band_buf);
    }
}

fn fill_sixel_band(band_slice: &[u8], w: usize, band_h: usize, target: u8, band_buf: &mut [u8]) {
    band_buf.fill(0);
    for row in 0..band_h {
        let bit = 1_u8 << row;
        let row_start = row * w;
        for (col, &c) in band_slice[row_start..row_start + w].iter().enumerate() {
            if c == target {
                band_buf[col] |= bit;
            }
        }
    }
}

fn push_sixel_rle(out: &mut String, band_buf: &[u8]) {
    let mut i = 0;
    while i < band_buf.len() {
        let val = band_buf[i];
        let mut run = 1_usize;
        while i + run < band_buf.len() && band_buf[i + run] == val {
            run += 1;
        }
        let ch = char::from(val + 63);
        if run >= 4 {
            let _ = write!(out, "!{run}{ch}");
        } else {
            for _ in 0..run {
                out.push(ch);
            }
        }
        i += run;
    }
}

fn quantize_6x7x6(red: u8, green: u8, blue: u8) -> u8 {
    let r = (u16::from(red) * 5 + 127) / 255;
    let g = (u16::from(green) * 6 + 127) / 255;
    let b = (u16::from(blue) * 5 + 127) / 255;
    u8::try_from(r * 42 + g * 6 + b).unwrap_or(0)
}

const fn palette_6x7x6_percent(idx: usize) -> (usize, usize, usize) {
    let r = idx / 42;
    let g = (idx % 42) / 6;
    let b = idx % 6;
    (r * 100 / 5, g * 100 / 6, b * 100 / 5)
}

/// Encodes RGBA8 pixels as a chunked Kitty Graphics Protocol sequence.
fn encode_kitty(rgba: &[u8], width: u32, height: u32, cols: u16, rows: u16) -> String {
    let b64 = encode_base64(rgba);
    let mut out = String::with_capacity(b64.len() + 256);
    let chunks: Vec<&[u8]> = b64.as_bytes().chunks(4096).collect();
    let last = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.into_iter().enumerate() {
        let more = u8::from(idx < last);
        let text = std::str::from_utf8(chunk).unwrap_or_default();
        if idx == 0 {
            let _ = write!(
                out,
                "\x1b_Ga=T,f=32,s={width},v={height},c={cols},r={rows},q=2,m={more};{text}\x1b\\"
            );
        } else {
            let _ = write!(out, "\x1b_Gm={more};{text}\x1b\\");
        }
    }
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for &[b0, b1, b2] in chunks {
        out.push(char::from(TABLE[usize::from(b0 >> 2)]));
        out.push(char::from(TABLE[usize::from(((b0 & 3) << 4) | (b1 >> 4))]));
        out.push(char::from(TABLE[usize::from(((b1 & 15) << 2) | (b2 >> 6))]));
        out.push(char::from(TABLE[usize::from(b2 & 63)]));
    }
    match rem {
        [b0] => {
            out.push(char::from(TABLE[usize::from(b0 >> 2)]));
            out.push(char::from(TABLE[usize::from((b0 & 3) << 4)]));
            out.push_str("==");
        }
        [b0, b1] => {
            out.push(char::from(TABLE[usize::from(b0 >> 2)]));
            out.push(char::from(TABLE[usize::from(((b0 & 3) << 4) | (b1 >> 4))]));
            out.push(char::from(TABLE[usize::from((b1 & 15) << 2)]));
            out.push('=');
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_sixel_and_kitty_streams() {
        let frame = RgbaFrame {
            width: 8,
            height: 8,
            rgba: [200, 80, 160, 255].repeat(64),
        };
        let area = Rect::new(4, 2, 20, 10);

        let sixel = encode_hd_image(GraphicsProtocol::Sixel, &frame, area);
        assert!(sixel.is_some());
        if let Some(img) = sixel {
            assert!(img.payload.starts_with("\x1bP0;1;0q"));
            assert!(img.payload.ends_with("\x1b\\"));
        }

        let kitty = encode_hd_image(GraphicsProtocol::Kitty, &frame, area);
        assert!(kitty.is_some());
        if let Some(img) = kitty {
            assert!(img.payload.starts_with("\x1b_Ga=T,f=32,"));
            assert!(img.payload.ends_with("\x1b\\"));
        }

        assert_eq!(encode_base64(b"kirck"), "a2lyY2s=");
    }
}
