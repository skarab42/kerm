//! UI-agnostic semantic color palettes (7 dark/light paired families), custom `.toml`
//! theme parsing, registry loading, and starter file scaffolding.
//!
//! Frontends (TUI, GUI, web) adapt [`ThemePalette`] and [`ThemeColor`] to their native styling
//! system without duplicating color tables or `.toml` parsing.

pub mod color;
pub mod contrast;
pub mod file;
mod palettes;
pub mod parser;
pub mod registry;
#[cfg(test)]
mod tests;

pub use self::{
    color::{ParseThemeColorError, format_color_toml, parse_color},
    contrast::{apca_lc, is_pure_black_or_white, wcag_contrast_ratio},
    file::{
        AutoThemeArg, ThemeCommandArg, ThemeEditTargetError, ThemeFileOutcome,
        create_and_open_theme_file, create_theme_file, normalize_custom_theme_name,
        open_existing_theme_file, parse_theme_command_arg, resolve_existing_theme_file,
        resolve_theme_edit_target,
    },
    registry::{PaletteEntry, PaletteRegistry},
};
pub use crate::presets::ThemePreset;

/// Reserved theme selector keyword enabling automatic light/dark switching (`--theme auto` /
/// `/theme auto`).
pub const AUTO_THEME_NAME: &str = "auto";

/// Host terminal or OS light/dark color-scheme polarity (DEC Mode 2031 / `CSI ? 997 ; n`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    /// Dark host background (`CSI ? 997 ; 1 n`).
    Dark,
    /// Light host background (`CSI ? 997 ; 2 n`).
    Light,
}

impl ColorScheme {
    /// Returns `true` when the reported color scheme is light.
    #[must_use]
    pub const fn is_light(self) -> bool {
        matches!(self, Self::Light)
    }
}

/// 24-bit sRGB color triplet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
}

impl Rgb {
    /// Creates a new [`Rgb`] triplet.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Standard 16 ANSI named colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedColor {
    /// ANSI color 0 (`black`).
    Black,
    /// ANSI color 1 (`red`).
    Red,
    /// ANSI color 2 (`green`).
    Green,
    /// ANSI color 3 (`yellow`).
    Yellow,
    /// ANSI color 4 (`blue`).
    Blue,
    /// ANSI color 5 (`magenta`).
    Magenta,
    /// ANSI color 6 (`cyan`).
    Cyan,
    /// ANSI color 7 (`gray`).
    Gray,
    /// ANSI color 8 (`dark-gray`).
    DarkGray,
    /// ANSI color 9 (`light-red`).
    LightRed,
    /// ANSI color 10 (`light-green`).
    LightGreen,
    /// ANSI color 11 (`light-yellow`).
    LightYellow,
    /// ANSI color 12 (`light-blue`).
    LightBlue,
    /// ANSI color 13 (`light-magenta`).
    LightMagenta,
    /// ANSI color 14 (`light-cyan`).
    LightCyan,
    /// ANSI color 15 (`white`).
    White,
}

/// UI-agnostic color token supported by built-in palettes and custom `.toml` theme files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeColor {
    /// Inherit the host/terminal default foreground or background color (`"reset"`).
    Reset,
    /// 24-bit sRGB color (`"#RRGGBB"`).
    Rgb(Rgb),
    /// Standard 16-color ANSI named token.
    Named(NamedColor),
    /// 256-color palette index (`0..=255`).
    Indexed(u8),
}

impl ThemeColor {
    /// Convenience constructor for [`ThemeColor::Rgb`].
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::Rgb(Rgb::new(r, g, b))
    }
}

/// UI-agnostic semantic color palette shared across all `kerm` frontends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    /// `true` for daylight / light-surface palettes, `false` for dark palettes.
    pub is_light: bool,
    /// Explicit surface background color for GUI/web frontends (terminals typically use `Reset`).
    pub surface_bg: ThemeColor,
    /// Explicit surface foreground color for GUI/web frontends.
    pub surface_fg: ThemeColor,
    /// Optional tonal background for the main reading canvas (`None` inherits terminal default).
    pub surface_base: Option<ThemeColor>,
    /// Optional tonal background for secondary panels (sidebar, status strip).
    pub surface_panel: Option<ThemeColor>,
    /// Optional tonal background for interactive inputs (composers, form inputs, modal filters).
    pub surface_input: Option<ThemeColor>,
    /// Optional tonal background for floating overlays (modals, toasts).
    pub surface_elevated: Option<ThemeColor>,
    /// Primary UI accent color (focused indicators, brand pill).
    pub accent: ThemeColor,
    /// Secondary UI accent color (links, highlights, metadata).
    pub accent_secondary: ThemeColor,
    /// High-contrast foreground color used inside solid accent pills/badges.
    pub badge_fg: ThemeColor,
    /// Focused pane/card border color.
    pub border_active: ThemeColor,
    /// Unfocused pane/card border color.
    pub border_inactive: ThemeColor,
    /// Subtle structural divider color.
    pub divider: ThemeColor,
    /// Primary body text color (`ThemeColor::Reset` adapts to terminal background).
    pub text: ThemeColor,
    /// Muted secondary text color (timestamps, hints, inactive labels).
    pub text_muted: ThemeColor,
    /// Selected list item background color.
    pub selection_bg: ThemeColor,
    /// Selected list item foreground color.
    pub selection_fg: ThemeColor,
    /// Unread count badge color.
    pub badge_unread: ThemeColor,
    /// Mention / urgent badge color.
    pub badge_mention: ThemeColor,
    /// Online presence indicator color.
    pub status_online: ThemeColor,
    /// Away presence indicator color.
    pub status_away: ThemeColor,
    /// Do-not-disturb presence indicator color.
    pub status_dnd: ThemeColor,
    /// Offline presence indicator color.
    pub status_offline: ThemeColor,
    /// Error / destructive action highlight color.
    pub error: ThemeColor,
    /// Deterministic palette for distinguishing authors/participants.
    pub nick_palette: [ThemeColor; 6],
}

impl ThemePalette {
    /// Returns a deterministic nickname color for `author` using FNV-1a hashing.
    #[must_use]
    pub fn nick_color(&self, author: &str) -> ThemeColor {
        self.nick_palette[nick_color_index(author, self.nick_palette.len())]
    }
}

/// Returns a deterministic FNV-1a palette index in `0..palette_len` (or `0` when `palette_len == 0`).
#[must_use]
pub fn nick_color_index(author: &str, palette_len: usize) -> usize {
    if palette_len == 0 {
        return 0;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in author.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    usize::try_from(hash % (palette_len as u64)).unwrap_or(0)
}
