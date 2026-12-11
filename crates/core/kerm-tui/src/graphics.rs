//! Shared terminal graphics primitives: `RgbaFrame`, truecolor half-blocks (`▀`), Kitty, and Sixel.

mod halfblocks;
mod hd;
#[cfg(test)]
mod tests;

pub use self::{
    halfblocks::{render_frame_halfblocks, render_halfblocks_centered},
    hd::{
        EncodedHdImage, clear_hd_graphics, clear_hd_on_deactivate, clear_hd_sequence,
        encode_hd_image, write_hd_image,
    },
};

/// Single decoded RGBA8 image or video frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaFrame {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Packed row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// Active image/video rendering protocol selected from terminal capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsProtocol {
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
    /// Honors `KERM_GRAPHICS=kitty|sixel|halfblocks` as an explicit override, and forces
    /// [`Self::Halfblocks`] when `monochrome` (`NO_COLOR`) is set or inside VS Code terminals.
    #[must_use]
    pub fn detect(monochrome: bool) -> Self {
        if monochrome {
            return Self::Halfblocks;
        }
        if let Ok(forced) = std::env::var("KERM_GRAPHICS")
            && let Some(parsed) = Self::parse_override(&forced)
        {
            return parsed;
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

    /// Parses a `KERM_GRAPHICS` override value (`kitty`, `sixel`, `halfblocks`, `off`, `none`).
    #[must_use]
    pub fn parse_override(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "kitty" => Some(Self::Kitty),
            "sixel" => Some(Self::Sixel),
            "halfblocks" | "off" | "none" => Some(Self::Halfblocks),
            _ => None,
        }
    }

    /// Returns `true` when this protocol draws pixel graphics directly to stdout after `draw()`.
    #[must_use]
    pub const fn is_hd(self) -> bool {
        matches!(self, Self::Kitty | Self::Sixel)
    }

    /// Returns the human-readable status label for this protocol (`"HD · Kitty"`, `"HD · Sixel"`,
    /// or `"Halfblocks"`).
    #[must_use]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Kitty => "HD · Kitty",
            Self::Sixel => "HD · Sixel",
            Self::Halfblocks => "Halfblocks",
        }
    }
}

/// Maps a destination pixel index `dst` in `0..dst_len` to its nearest source index in `0..src_len`.
pub(super) const fn map_coord(dst: usize, src_len: usize, dst_len: usize) -> usize {
    if dst_len == 0 || src_len == 0 {
        return 0;
    }
    let mapped = dst.saturating_mul(src_len) / dst_len;
    let max_idx = src_len - 1;
    if mapped > max_idx { max_idx } else { mapped }
}

/// Samples `(col, row)` from `frame` using overflow-safe indexing and composites over the dark matte.
pub(super) fn sample_matte_rgb(frame: &RgbaFrame, col: usize, row: usize) -> (u8, u8, u8) {
    const MATTE: (u8, u8, u8) = (24, 24, 32);
    let idx = usize::try_from(frame.width)
        .ok()
        .and_then(|width| row.checked_mul(width))
        .and_then(|base| base.checked_add(col))
        .and_then(|px| px.checked_mul(4));
    let Some(pixel) = idx.and_then(|i| frame.rgba.get(i..i.checked_add(4)?)) else {
        return MATTE;
    };
    let alpha = u16::from(pixel[3]);
    let inv = 255 - alpha;
    let blend = |fg: u8, bg: u8| {
        u8::try_from((u16::from(fg) * alpha + u16::from(bg) * inv) / 255).unwrap_or(bg)
    };
    (
        blend(pixel[0], MATTE.0),
        blend(pixel[1], MATTE.1),
        blend(pixel[2], MATTE.2),
    )
}
