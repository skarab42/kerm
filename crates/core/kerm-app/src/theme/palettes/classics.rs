//! MIT-licensed open-source classic theme families (`catppuccin`, `tokyo`, `rose-pine`).
//!
//! Attributions:
//! - **Catppuccin (Mocha & Latte):** Copyright (c) 2021 Catppuccin, MIT License
//!   (<https://github.com/catppuccin/catppuccin>).
//! - **Tokyo Night (Night & Day):** Copyright (c) 2021 Folke Lemaitre, MIT License
//!   (<https://github.com/folke/tokyonight.nvim>).
//! - **Rosé Pine (Main & Dawn):** Copyright (c) 2021 Rosé Pine, MIT License
//!   (<https://github.com/rose-pine/rose-pine-theme>).
//!
//! Where an official token falls below WCAG 2.1 AA (`4.5:1` text / `3.0:1` UI) across the
//! 4-level tonal surfaces or `kerm`'s APCA contract, only OKLCH lightness is nudged minimally
//! while preserving the official hue (noted inline).

use super::super::{ThemeColor, ThemePalette};

impl ThemePalette {
    /// Catppuccin Mocha dark palette (MIT — Catppuccin).
    ///
    /// Uses official Mocha surfaces/accents (`Base #1E1E2E`, `Mantle #181825`, `Surface0 #313244`,
    /// `Mauve #CBA6F7`, `Blue #89B4FA`, `Green #A6E3A1`, `Red #F38BA8`, `Yellow #F9E2AF`).
    /// Minimal OKLCH lightness nudges: `divider` (`#585B70` -> `#606378`), `text_muted`
    /// (`#A6ADC8` -> `#AFB6D1`), and `selection_bg`/`selection_fg` for APCA `>= 75`.
    pub const CATPPUCCIN_MOCHA: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(30, 30, 46),
        surface_fg: ThemeColor::rgb(205, 214, 244),
        surface_base: Some(ThemeColor::rgb(30, 30, 46)),
        surface_panel: Some(ThemeColor::rgb(24, 24, 37)),
        surface_input: Some(ThemeColor::rgb(40, 41, 61)),
        surface_elevated: Some(ThemeColor::rgb(49, 50, 68)),
        accent: ThemeColor::rgb(203, 166, 247),
        accent_secondary: ThemeColor::rgb(137, 180, 250),
        badge_fg: ThemeColor::rgb(17, 17, 27),
        border_active: ThemeColor::rgb(203, 166, 247),
        border_inactive: ThemeColor::rgb(127, 132, 156),
        divider: ThemeColor::rgb(96, 99, 120),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(175, 182, 209),
        selection_bg: ThemeColor::rgb(56, 58, 79),
        selection_fg: ThemeColor::rgb(220, 226, 250),
        badge_unread: ThemeColor::rgb(166, 227, 161),
        badge_mention: ThemeColor::rgb(243, 139, 168),
        status_online: ThemeColor::rgb(166, 227, 161),
        status_away: ThemeColor::rgb(249, 226, 175),
        status_dnd: ThemeColor::rgb(243, 139, 168),
        status_offline: ThemeColor::rgb(127, 132, 156),
        error: ThemeColor::rgb(243, 139, 168),
        nick_palette: [
            ThemeColor::rgb(137, 220, 235),
            ThemeColor::rgb(148, 226, 213),
            ThemeColor::rgb(166, 227, 161),
            ThemeColor::rgb(249, 226, 175),
            ThemeColor::rgb(250, 179, 135),
            ThemeColor::rgb(245, 194, 231),
        ],
    };

    /// Catppuccin Latte light palette (MIT — Catppuccin).
    ///
    /// Uses official Latte surfaces (`Base #EFF1F5`, `Mantle #E6E9EF`, `Crust #DCE0E8`,
    /// `Text #4C4F69`, `Subtext1 #5C5F77`). Accents, status, and nick tokens are darkened
    /// minimally in OKLCH lightness (preserving official Latte hues) to clear WCAG 2.1 AA
    /// over `Crust #DCE0E8`.
    pub const CATPPUCCIN_LATTE: Self = Self {
        is_light: true,
        surface_bg: ThemeColor::rgb(239, 241, 245),
        surface_fg: ThemeColor::rgb(76, 79, 105),
        surface_base: Some(ThemeColor::rgb(239, 241, 245)),
        surface_panel: Some(ThemeColor::rgb(230, 233, 239)),
        surface_input: Some(ThemeColor::rgb(220, 224, 232)),
        surface_elevated: Some(ThemeColor::rgb(247, 248, 250)),
        accent: ThemeColor::rgb(129, 46, 230),
        accent_secondary: ThemeColor::rgb(12, 86, 228),
        badge_fg: ThemeColor::rgb(239, 241, 245),
        border_active: ThemeColor::rgb(129, 46, 230),
        border_inactive: ThemeColor::rgb(122, 125, 145),
        divider: ThemeColor::rgb(188, 192, 204),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(92, 95, 119),
        selection_bg: ThemeColor::rgb(213, 218, 232),
        selection_fg: ThemeColor::rgb(37, 40, 60),
        badge_unread: ThemeColor::rgb(0, 115, 0),
        badge_mention: ThemeColor::rgb(199, 0, 48),
        status_online: ThemeColor::rgb(47, 145, 22),
        status_away: ThemeColor::rgb(186, 107, 0),
        status_dnd: ThemeColor::rgb(210, 15, 57),
        status_offline: ThemeColor::rgb(122, 125, 145),
        error: ThemeColor::rgb(199, 0, 48),
        nick_palette: [
            ThemeColor::rgb(0, 103, 163),
            ThemeColor::rgb(0, 110, 117),
            ThemeColor::rgb(0, 115, 0),
            ThemeColor::rgb(154, 78, 0),
            ThemeColor::rgb(192, 35, 0),
            ThemeColor::rgb(165, 53, 139),
        ],
    };

    /// Tokyo Night dark palette (MIT — `folke/tokyonight.nvim`).
    ///
    /// Uses official Night surfaces and accents (`bg #1A1B26`, `bg_dark #16161E`, `storm #24283B`,
    /// `bg_highlight #292E42`, `blue #7AA2F7`, `cyan #7DCFFF`, `green #9ECE6A`, `red #F7768E`,
    /// `yellow #E0AF68`). Minimal OKLCH lightness lifts on `surface_fg` (`#C0CAF5` -> `#C8D1F7`),
    /// `text_muted` (`#A9B1D6` -> `#ACB4D9`), `divider`, and `selection_bg`/`selection_fg` for APCA.
    pub const TOKYO_NIGHT: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(26, 27, 38),
        surface_fg: ThemeColor::rgb(200, 209, 247),
        surface_base: Some(ThemeColor::rgb(26, 27, 38)),
        surface_panel: Some(ThemeColor::rgb(22, 22, 30)),
        surface_input: Some(ThemeColor::rgb(36, 40, 59)),
        surface_elevated: Some(ThemeColor::rgb(41, 46, 66)),
        accent: ThemeColor::rgb(122, 162, 247),
        accent_secondary: ThemeColor::rgb(125, 207, 255),
        badge_fg: ThemeColor::rgb(22, 22, 30),
        border_active: ThemeColor::rgb(122, 162, 247),
        border_inactive: ThemeColor::rgb(115, 122, 162),
        divider: ThemeColor::rgb(88, 97, 139),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(172, 180, 217),
        selection_bg: ThemeColor::rgb(42, 55, 93),
        selection_fg: ThemeColor::rgb(220, 227, 251),
        badge_unread: ThemeColor::rgb(158, 206, 106),
        badge_mention: ThemeColor::rgb(247, 118, 142),
        status_online: ThemeColor::rgb(158, 206, 106),
        status_away: ThemeColor::rgb(224, 175, 104),
        status_dnd: ThemeColor::rgb(247, 118, 142),
        status_offline: ThemeColor::rgb(115, 122, 162),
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

    /// Tokyo Day light palette (MIT — `folke/tokyonight.nvim`).
    ///
    /// Uses official Day base/panel surfaces (`bg #E1E2E7`, `bg_dark #D5D6DB`) and official
    /// status tokens (`#587539`, `#8C6C3E`, `#C64343`). Text-bearing accents and nicks are
    /// darkened minimally in OKLCH lightness (preserving official hues) for WCAG 2.1 AA over
    /// `surface_input #CBCED8`.
    pub const TOKYO_DAY: Self = Self {
        is_light: true,
        surface_bg: ThemeColor::rgb(225, 226, 231),
        surface_fg: ThemeColor::rgb(42, 59, 110),
        surface_base: Some(ThemeColor::rgb(225, 226, 231)),
        surface_panel: Some(ThemeColor::rgb(213, 214, 219)),
        surface_input: Some(ThemeColor::rgb(203, 206, 216)),
        surface_elevated: Some(ThemeColor::rgb(239, 239, 242)),
        accent: ThemeColor::rgb(0, 82, 187),
        accent_secondary: ThemeColor::rgb(0, 94, 131),
        badge_fg: ThemeColor::rgb(239, 239, 242),
        border_active: ThemeColor::rgb(0, 82, 187),
        border_inactive: ThemeColor::rgb(104, 112, 154),
        divider: ThemeColor::rgb(180, 181, 185),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(73, 85, 131),
        selection_bg: ThemeColor::rgb(200, 208, 232),
        selection_fg: ThemeColor::rgb(22, 32, 64),
        badge_unread: ThemeColor::rgb(67, 95, 35),
        badge_mention: ThemeColor::rgb(167, 36, 42),
        status_online: ThemeColor::rgb(88, 117, 57),
        status_away: ThemeColor::rgb(140, 108, 62),
        status_dnd: ThemeColor::rgb(198, 67, 67),
        status_offline: ThemeColor::rgb(104, 112, 154),
        error: ThemeColor::rgb(167, 36, 42),
        nick_palette: [
            ThemeColor::rgb(40, 96, 89),
            ThemeColor::rgb(109, 59, 176),
            ThemeColor::rgb(0, 94, 131),
            ThemeColor::rgb(67, 95, 35),
            ThemeColor::rgb(146, 63, 0),
            ThemeColor::rgb(167, 36, 42),
        ],
    };

    /// Rosé Pine dark palette (MIT — Rosé Pine).
    ///
    /// Uses official Main surfaces and accents (`Base #191724`, `Surface #1F1D2E`,
    /// `Overlay #26233A`, `Highlight Med #403D52`, `Text #E0DEF4`, `Iris #C4A7E7`, `Foam #9CCFD8`,
    /// `Love #EB6F92`, `Gold #F6C177`, `Rose #EBBCBA`). Minimal OKLCH lightness lifts on
    /// `text_muted` (`#908CAA` -> `#B6B2D1`), `divider`, `border_inactive`, and `Pine` nick slot.
    pub const ROSE_PINE: Self = Self {
        is_light: false,
        surface_bg: ThemeColor::rgb(25, 23, 36),
        surface_fg: ThemeColor::rgb(224, 222, 244),
        surface_base: Some(ThemeColor::rgb(25, 23, 36)),
        surface_panel: Some(ThemeColor::rgb(31, 29, 46)),
        surface_input: Some(ThemeColor::rgb(38, 35, 58)),
        surface_elevated: Some(ThemeColor::rgb(46, 42, 68)),
        accent: ThemeColor::rgb(196, 167, 231),
        accent_secondary: ThemeColor::rgb(156, 207, 216),
        badge_fg: ThemeColor::rgb(25, 23, 36),
        border_active: ThemeColor::rgb(196, 167, 231),
        border_inactive: ThemeColor::rgb(120, 116, 144),
        divider: ThemeColor::rgb(98, 95, 119),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(182, 178, 209),
        selection_bg: ThemeColor::rgb(64, 61, 82),
        selection_fg: ThemeColor::rgb(224, 222, 244),
        badge_unread: ThemeColor::rgb(156, 207, 216),
        badge_mention: ThemeColor::rgb(235, 111, 146),
        status_online: ThemeColor::rgb(156, 207, 216),
        status_away: ThemeColor::rgb(246, 193, 119),
        status_dnd: ThemeColor::rgb(235, 111, 146),
        status_offline: ThemeColor::rgb(120, 116, 144),
        error: ThemeColor::rgb(235, 111, 146),
        nick_palette: [
            ThemeColor::rgb(235, 188, 186),
            ThemeColor::rgb(156, 207, 216),
            ThemeColor::rgb(246, 193, 119),
            ThemeColor::rgb(235, 111, 146),
            ThemeColor::rgb(91, 157, 185),
            ThemeColor::rgb(180, 216, 224),
        ],
    };

    /// Rosé Pine Dawn light palette (MIT — Rosé Pine).
    ///
    /// Uses official Dawn surfaces (`Base #FAF4ED`, `Overlay #F2E9E1`, `Surface #FFFAF3`,
    /// `Highlight Med #DFDAD9`, `Highlight High #CECACD`, `Text #575279`, `Pine #286983`,
    /// `Subtle #797593`). Accents (`Iris`, `Love`, `Gold`, `Rose`, `Foam`) and `selection_fg`
    /// are darkened minimally in OKLCH lightness (preserving official hues) for WCAG 2.1 AA.
    pub const ROSE_PINE_DAWN: Self = Self {
        is_light: true,
        surface_bg: ThemeColor::rgb(250, 244, 237),
        surface_fg: ThemeColor::rgb(87, 82, 121),
        surface_base: Some(ThemeColor::rgb(250, 244, 237)),
        surface_panel: Some(ThemeColor::rgb(242, 233, 225)),
        surface_input: Some(ThemeColor::rgb(234, 224, 215)),
        surface_elevated: Some(ThemeColor::rgb(255, 250, 243)),
        accent: ThemeColor::rgb(112, 91, 136),
        accent_secondary: ThemeColor::rgb(40, 105, 131),
        badge_fg: ThemeColor::rgb(255, 250, 243),
        border_active: ThemeColor::rgb(112, 91, 136),
        border_inactive: ThemeColor::rgb(121, 117, 147),
        divider: ThemeColor::rgb(206, 202, 205),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::rgb(100, 96, 124),
        selection_bg: ThemeColor::rgb(223, 218, 217),
        selection_fg: ThemeColor::rgb(54, 49, 82),
        badge_unread: ThemeColor::rgb(40, 105, 131),
        badge_mention: ThemeColor::rgb(153, 75, 98),
        status_online: ThemeColor::rgb(40, 105, 131),
        status_away: ThemeColor::rgb(184, 110, 0),
        status_dnd: ThemeColor::rgb(180, 99, 122),
        status_offline: ThemeColor::rgb(121, 117, 147),
        error: ThemeColor::rgb(153, 75, 98),
        nick_palette: [
            ThemeColor::rgb(155, 76, 74),
            ThemeColor::rgb(45, 108, 119),
            ThemeColor::rgb(152, 81, 0),
            ThemeColor::rgb(153, 75, 98),
            ThemeColor::rgb(40, 105, 131),
            ThemeColor::rgb(110, 86, 143),
        ],
    };
}
