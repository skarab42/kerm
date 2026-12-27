//! UI-agnostic semantic color palettes (`charm`, `tokyo`, `laurent`, `light`), custom `.toml`
//! theme parsing, registry loading, and starter file scaffolding.
//!
//! Frontends (TUI, GUI, web) adapt [`ThemePalette`] and [`ThemeColor`] to their native styling
//! system without duplicating color tables or `.toml` parsing.

pub mod color;
pub mod contrast;
pub mod file;
pub mod parser;
pub mod registry;
#[cfg(test)]
mod tests;

pub use self::{
    color::{ParseThemeColorError, format_color_toml, parse_color},
    contrast::{apca_lc, is_pure_black_or_white, wcag_contrast_ratio},
    file::{
        ThemeCommandArg, ThemeEditTargetError, ThemeFileOutcome, create_and_open_theme_file,
        create_theme_file, normalize_custom_theme_name, open_existing_theme_file,
        parse_theme_command_arg, resolve_existing_theme_file, resolve_theme_edit_target,
    },
    registry::{PaletteEntry, PaletteRegistry},
};
pub use crate::presets::ThemePreset;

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
    /// Built-in `charm` palette.
    pub const CHARM: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(24, 24, 37),
        surface_fg: ThemeColor::rgb(235, 237, 250),
        surface_base: Some(ThemeColor::rgb(24, 24, 37)),
        surface_panel: Some(ThemeColor::rgb(30, 30, 46)),
        surface_input: Some(ThemeColor::rgb(36, 36, 54)),
        surface_elevated: Some(ThemeColor::rgb(42, 42, 62)),
        accent: ThemeColor::rgb(177, 156, 255),
        accent_secondary: ThemeColor::rgb(102, 217, 239),
        badge_fg: ThemeColor::rgb(24, 24, 37),
        border_active: ThemeColor::rgb(177, 156, 255),
        border_inactive: ThemeColor::rgb(112, 117, 144),
        divider: ThemeColor::rgb(94, 98, 122),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(176, 181, 206),
        selection_bg: ThemeColor::rgb(49, 47, 68),
        selection_fg: ThemeColor::rgb(235, 237, 250),
        badge_unread: ThemeColor::rgb(116, 224, 179),
        badge_mention: ThemeColor::rgb(255, 121, 168),
        status_online: ThemeColor::rgb(116, 224, 179),
        status_away: ThemeColor::rgb(249, 214, 122),
        status_dnd: ThemeColor::rgb(255, 121, 168),
        status_offline: ThemeColor::rgb(108, 112, 134),
        error: ThemeColor::rgb(255, 112, 132),
        nick_palette: [
            ThemeColor::rgb(255, 178, 122),
            ThemeColor::rgb(102, 217, 239),
            ThemeColor::rgb(116, 224, 179),
            ThemeColor::rgb(249, 214, 122),
            ThemeColor::rgb(255, 158, 181),
            ThemeColor::rgb(137, 180, 250),
        ],
    };

    /// Built-in `tokyo` palette.
    pub const TOKYO: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(26, 27, 38),
        surface_fg: ThemeColor::rgb(216, 222, 248),
        surface_base: Some(ThemeColor::rgb(26, 27, 38)),
        surface_panel: Some(ThemeColor::rgb(31, 33, 47)),
        surface_input: Some(ThemeColor::rgb(37, 40, 57)),
        surface_elevated: Some(ThemeColor::rgb(43, 47, 67)),
        accent: ThemeColor::rgb(130, 170, 255),
        accent_secondary: ThemeColor::rgb(125, 207, 255),
        badge_fg: ThemeColor::rgb(26, 27, 38),
        border_active: ThemeColor::rgb(130, 170, 255),
        border_inactive: ThemeColor::rgb(110, 119, 154),
        divider: ThemeColor::rgb(94, 102, 134),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(176, 186, 222),
        selection_bg: ThemeColor::rgb(40, 52, 87),
        selection_fg: ThemeColor::rgb(226, 232, 252),
        badge_unread: ThemeColor::rgb(158, 206, 106),
        badge_mention: ThemeColor::rgb(247, 118, 142),
        status_online: ThemeColor::rgb(158, 206, 106),
        status_away: ThemeColor::rgb(224, 175, 104),
        status_dnd: ThemeColor::rgb(247, 118, 142),
        status_offline: ThemeColor::rgb(86, 95, 137),
        error: ThemeColor::rgb(247, 118, 142),
        nick_palette: [
            ThemeColor::rgb(115, 218, 202),
            ThemeColor::rgb(187, 154, 247),
            ThemeColor::rgb(125, 207, 255),
            ThemeColor::rgb(158, 206, 106),
            ThemeColor::rgb(255, 158, 100),
            ThemeColor::rgb(247, 118, 142),
        ],
    };

    /// Built-in `laurent` palette.
    pub const LAURENT: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(42, 37, 33),
        surface_fg: ThemeColor::rgb(246, 239, 222),
        surface_base: Some(ThemeColor::rgb(42, 37, 33)),
        surface_panel: Some(ThemeColor::rgb(49, 43, 38)),
        surface_input: Some(ThemeColor::rgb(57, 50, 44)),
        surface_elevated: Some(ThemeColor::rgb(65, 57, 50)),
        accent: ThemeColor::rgb(235, 224, 198),
        accent_secondary: ThemeColor::rgb(204, 186, 152),
        badge_fg: ThemeColor::rgb(42, 37, 33),
        border_active: ThemeColor::rgb(235, 224, 198),
        border_inactive: ThemeColor::rgb(134, 125, 112),
        divider: ThemeColor::rgb(116, 108, 96),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(194, 184, 166),
        selection_bg: ThemeColor::rgb(74, 67, 58),
        selection_fg: ThemeColor::rgb(246, 239, 222),
        badge_unread: ThemeColor::rgb(186, 198, 134),
        badge_mention: ThemeColor::rgb(196, 72, 82),
        status_online: ThemeColor::rgb(164, 184, 112),
        status_away: ThemeColor::rgb(218, 186, 116),
        status_dnd: ThemeColor::rgb(196, 72, 82),
        status_offline: ThemeColor::rgb(124, 115, 102),
        error: ThemeColor::rgb(214, 86, 94),
        nick_palette: [
            ThemeColor::rgb(142, 174, 166),
            ThemeColor::rgb(204, 186, 152),
            ThemeColor::rgb(176, 162, 136),
            ThemeColor::rgb(196, 72, 82),
            ThemeColor::rgb(164, 184, 112),
            ThemeColor::rgb(218, 186, 116),
        ],
    };

    /// Built-in `light` palette.
    pub const LIGHT: Self = Self {
        is_light: true,
        surface_bg: ThemeColor::rgb(248, 248, 250),
        surface_fg: ThemeColor::rgb(28, 28, 42),
        surface_base: Some(ThemeColor::rgb(248, 248, 250)),
        surface_panel: Some(ThemeColor::rgb(240, 241, 245)),
        surface_input: Some(ThemeColor::rgb(233, 235, 242)),
        surface_elevated: Some(ThemeColor::rgb(252, 252, 254)),
        accent: ThemeColor::rgb(108, 72, 204),
        accent_secondary: ThemeColor::rgb(0, 118, 152),
        badge_fg: ThemeColor::rgb(248, 248, 250),
        border_active: ThemeColor::rgb(108, 72, 204),
        border_inactive: ThemeColor::rgb(166, 172, 188),
        divider: ThemeColor::rgb(196, 200, 212),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(96, 102, 120),
        selection_bg: ThemeColor::rgb(226, 222, 244),
        selection_fg: ThemeColor::rgb(28, 28, 42),
        badge_unread: ThemeColor::rgb(18, 134, 86),
        badge_mention: ThemeColor::rgb(196, 38, 86),
        status_online: ThemeColor::rgb(18, 134, 86),
        status_away: ThemeColor::rgb(176, 116, 10),
        status_dnd: ThemeColor::rgb(196, 38, 86),
        status_offline: ThemeColor::rgb(138, 144, 160),
        error: ThemeColor::rgb(196, 36, 56),
        nick_palette: [
            ThemeColor::rgb(196, 86, 36),
            ThemeColor::rgb(0, 118, 152),
            ThemeColor::rgb(18, 134, 86),
            ThemeColor::rgb(176, 116, 10),
            ThemeColor::rgb(184, 48, 108),
            ThemeColor::rgb(42, 96, 196),
        ],
    };

    /// Builds a [`ThemePalette`] from a built-in [`ThemePreset`].
    #[must_use]
    pub const fn from_preset(preset: ThemePreset) -> Self {
        [Self::CHARM, Self::TOKYO, Self::LAURENT, Self::LIGHT][preset as usize]
    }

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
