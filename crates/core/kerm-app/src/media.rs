//! Shared UI-agnostic media frame primitives (`RgbaFrame`).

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
