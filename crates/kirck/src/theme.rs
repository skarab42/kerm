//! Semantic UI theme definitions (`charm`, `tokyo`, `retro`, `light`) and `NO_COLOR` support.
//!
//! Widgets must consume [`Theme`] tokens rather than hardcoding terminal colors.

use clap::ValueEnum;
use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

/// Built-in UI theme presets selectable via `--theme` or `/theme`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ThemePreset {
    /// Charmbracelet-inspired palette with soft lavender, cyan, mint, and coral accents.
    #[default]
    Charm,
    /// Tokyo Night-inspired palette (indigo, cyan, peach, soft rose).
    Tokyo,
    /// Classic Nintendo-inspired retro palette (warm cream, beige, taupe, burgundy).
    Retro,
    /// High-contrast daylight palette tuned for light terminal backgrounds.
    Light,
}

impl ThemePreset {
    /// Canonical list of all built-in theme presets.
    pub(crate) const ALL: &[Self] = &[Self::Charm, Self::Tokyo, Self::Retro, Self::Light];

    /// Parses a preset name case-insensitively (`charm`, `tokyo`, `retro`).
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        let needle = raw.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|preset| preset.as_str().eq_ignore_ascii_case(needle))
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub(crate) fn available_names() -> String {
        Self::ALL
            .iter()
            .map(|preset| preset.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Returns the canonical lowercase identifier for this preset.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Charm => "charm",
            Self::Tokyo => "tokyo",
            Self::Retro => "retro",
            Self::Light => "light",
        }
    }
}

/// Semantic color tokens used across all `kirck` widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Theme {
    pub(crate) monochrome: bool,
    pub(crate) accent: Color,
    pub(crate) accent_secondary: Color,
    pub(crate) badge_fg: Color,
    pub(crate) border_active: Color,
    pub(crate) border_inactive: Color,
    pub(crate) divider: Color,
    pub(crate) text: Color,
    pub(crate) text_muted: Color,
    pub(crate) selection_bg: Color,
    pub(crate) selection_fg: Color,
    pub(crate) badge_unread: Color,
    pub(crate) badge_mention: Color,
    pub(crate) status_online: Color,
    pub(crate) status_away: Color,
    pub(crate) status_dnd: Color,
    pub(crate) status_offline: Color,
    pub(crate) error: Color,
    pub(crate) nick_palette: [Color; 6],
}

impl Theme {
    /// Returns `true` when the `NO_COLOR` environment variable is set and non-empty
    /// (per <https://no-color.org/>).
    #[must_use]
    pub(crate) fn env_no_color() -> bool {
        std::env::var_os("NO_COLOR").is_some_and(|val| !val.is_empty())
    }

    /// Resolves a [`Theme`] for `preset`, returning [`Self::monochrome`] when `no_color` is active.
    #[must_use]
    pub(crate) const fn resolve(preset: ThemePreset, no_color: bool) -> Self {
        if no_color {
            Self::monochrome()
        } else {
            Self::from_preset(preset)
        }
    }

    /// Builds a [`Theme`] from a built-in [`ThemePreset`].
    #[must_use]
    pub(crate) const fn from_preset(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::Charm => Self::charm(),
            ThemePreset::Tokyo => Self::tokyo(),
            ThemePreset::Retro => Self::retro(),
            ThemePreset::Light => Self::light(),
        }
    }

    /// Colorless theme adhering to `NO_COLOR` using terminal modifiers (`REVERSED`, `BOLD`, `DIM`).
    #[must_use]
    pub(crate) const fn monochrome() -> Self {
        Self {
            monochrome: true,
            accent: Color::Reset,
            accent_secondary: Color::Reset,
            badge_fg: Color::Reset,
            border_active: Color::Reset,
            border_inactive: Color::Reset,
            divider: Color::Reset,
            text: Color::Reset,
            text_muted: Color::Reset,
            selection_bg: Color::Reset,
            selection_fg: Color::Reset,
            badge_unread: Color::Reset,
            badge_mention: Color::Reset,
            status_online: Color::Reset,
            status_away: Color::Reset,
            status_dnd: Color::Reset,
            status_offline: Color::Reset,
            error: Color::Reset,
            nick_palette: [Color::Reset; 6],
        }
    }

    const fn charm() -> Self {
        Self {
            monochrome: false,
            accent: Color::Rgb(177, 156, 255), // soft lavender
            accent_secondary: Color::Rgb(102, 217, 239), // soft cyan
            badge_fg: Color::Rgb(24, 24, 37),
            border_active: Color::Rgb(177, 156, 255),
            border_inactive: Color::Rgb(78, 82, 102),
            divider: Color::Rgb(62, 65, 84),
            text: Color::Reset,
            text_muted: Color::Rgb(138, 143, 168),
            selection_bg: Color::Rgb(49, 47, 68),
            selection_fg: Color::Rgb(245, 245, 255),
            badge_unread: Color::Rgb(116, 224, 179),  // mint
            badge_mention: Color::Rgb(255, 121, 168), // coral/pink
            status_online: Color::Rgb(116, 224, 179),
            status_away: Color::Rgb(249, 214, 122),
            status_dnd: Color::Rgb(255, 121, 168),
            status_offline: Color::Rgb(108, 112, 134),
            error: Color::Rgb(255, 112, 132),
            nick_palette: [
                Color::Rgb(255, 178, 122), // warm peach (keeps lavender accent reserved for UI)
                Color::Rgb(102, 217, 239), // soft cyan
                Color::Rgb(116, 224, 179), // mint
                Color::Rgb(249, 214, 122), // warm yellow
                Color::Rgb(255, 158, 181), // soft rose
                Color::Rgb(137, 180, 250), // sky blue
            ],
        }
    }

    const fn tokyo() -> Self {
        Self {
            monochrome: false,
            accent: Color::Rgb(122, 162, 247), // tokyo blue
            accent_secondary: Color::Rgb(125, 207, 255), // ice cyan
            badge_fg: Color::Rgb(26, 27, 38),
            border_active: Color::Rgb(122, 162, 247),
            border_inactive: Color::Rgb(65, 72, 104),
            divider: Color::Rgb(52, 59, 88),
            text: Color::Reset,
            text_muted: Color::Rgb(130, 140, 176),
            selection_bg: Color::Rgb(40, 52, 87),
            selection_fg: Color::Rgb(192, 202, 245),
            badge_unread: Color::Rgb(158, 206, 106), // sage green
            badge_mention: Color::Rgb(247, 118, 142), // rose
            status_online: Color::Rgb(158, 206, 106),
            status_away: Color::Rgb(224, 175, 104),
            status_dnd: Color::Rgb(247, 118, 142),
            status_offline: Color::Rgb(86, 95, 137),
            error: Color::Rgb(247, 118, 142),
            nick_palette: [
                Color::Rgb(115, 218, 202), // tokyo teal (keeps accent blue reserved for UI)
                Color::Rgb(187, 154, 247), // soft purple
                Color::Rgb(125, 207, 255), // ice cyan
                Color::Rgb(158, 206, 106), // sage green
                Color::Rgb(255, 158, 100), // peach
                Color::Rgb(247, 118, 142), // rose
            ],
        }
    }

    /// Classic Nintendo-inspired palette: three warm beige/cream/taupe tones + Famicom burgundy.
    const fn retro() -> Self {
        Self {
            monochrome: false,
            accent: Color::Rgb(235, 224, 198), // warm Famicom cream
            accent_secondary: Color::Rgb(204, 186, 152), // sand beige
            badge_fg: Color::Rgb(42, 37, 33),
            border_active: Color::Rgb(235, 224, 198),
            border_inactive: Color::Rgb(124, 115, 102), // retro console plastic gray-beige
            divider: Color::Rgb(96, 89, 79),
            text: Color::Reset,
            text_muted: Color::Rgb(154, 143, 126),
            selection_bg: Color::Rgb(74, 67, 58),
            selection_fg: Color::Rgb(248, 242, 226),
            badge_unread: Color::Rgb(186, 198, 134), // Game Boy olive-sage
            badge_mention: Color::Rgb(196, 72, 82),  // Famicom burgundy-red
            status_online: Color::Rgb(164, 184, 112), // Game Boy green
            status_away: Color::Rgb(218, 186, 116),  // warm gold-beige
            status_dnd: Color::Rgb(196, 72, 82),
            status_offline: Color::Rgb(124, 115, 102),
            error: Color::Rgb(214, 86, 94),
            nick_palette: [
                Color::Rgb(142, 174, 166), // retro slate-teal (keeps cream accent reserved for UI)
                Color::Rgb(204, 186, 152), // sand beige
                Color::Rgb(176, 162, 136), // warm taupe
                Color::Rgb(196, 72, 82),   // Famicom burgundy
                Color::Rgb(164, 184, 112), // Game Boy olive
                Color::Rgb(218, 186, 116), // warm gold
            ],
        }
    }

    /// High-contrast daylight palette tuned for light terminal backgrounds.
    const fn light() -> Self {
        Self {
            monochrome: false,
            accent: Color::Rgb(108, 72, 204), // deep lavender-indigo
            accent_secondary: Color::Rgb(0, 118, 152), // deep cyan-teal
            badge_fg: Color::Rgb(255, 255, 255),
            border_active: Color::Rgb(108, 72, 204),
            border_inactive: Color::Rgb(166, 172, 188),
            divider: Color::Rgb(200, 204, 216),
            text: Color::Reset,
            text_muted: Color::Rgb(100, 106, 124),
            selection_bg: Color::Rgb(226, 222, 246),
            selection_fg: Color::Rgb(28, 28, 42),
            badge_unread: Color::Rgb(18, 134, 86),  // deep mint
            badge_mention: Color::Rgb(196, 38, 86), // deep rose
            status_online: Color::Rgb(18, 134, 86),
            status_away: Color::Rgb(176, 116, 10),
            status_dnd: Color::Rgb(196, 38, 86),
            status_offline: Color::Rgb(138, 144, 160),
            error: Color::Rgb(196, 36, 56),
            nick_palette: [
                Color::Rgb(196, 86, 36),  // terracotta (keeps indigo accent reserved for UI)
                Color::Rgb(0, 118, 152),  // deep cyan-teal
                Color::Rgb(18, 134, 86),  // deep mint
                Color::Rgb(176, 116, 10), // amber
                Color::Rgb(184, 48, 108), // berry
                Color::Rgb(42, 96, 196),  // cobalt
            ],
        }
    }

    /// Returns a deterministic nickname color for `author` using FNV-1a hashing.
    #[must_use]
    pub(crate) fn nick_color(&self, author: &str) -> Color {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in author.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        let len = self.nick_palette.len();
        let idx = usize::try_from(hash % (len as u64)).unwrap_or(0);
        self.nick_palette[idx]
    }

    /// Returns the border style for a card/pane based on focus state.
    #[must_use]
    pub(crate) fn border_style(&self, focused: bool) -> Style {
        if focused {
            Style::default().fg(self.border_active)
        } else {
            Style::default().fg(self.border_inactive)
        }
    }

    /// Returns the title style for a card/pane based on focus state.
    #[must_use]
    pub(crate) fn title_style(&self, focused: bool) -> Style {
        if focused {
            Style::default()
                .fg(self.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(self.text_muted)
        }
    }

    /// Returns a high-contrast pill badge style (`bg = accent, fg = badge_fg`, or `REVERSED` in `NO_COLOR`).
    #[must_use]
    pub(crate) fn pill_style(&self) -> Style {
        if self.monochrome {
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default()
                .bg(self.accent)
                .fg(self.badge_fg)
                .add_modifier(Modifier::BOLD)
        }
    }

    /// Returns the active list-item selection style (uses `REVERSED` in `NO_COLOR` mode).
    #[must_use]
    pub(crate) fn selection_style(&self) -> Style {
        if self.monochrome {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().bg(self.selection_bg).fg(self.selection_fg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Theme, ThemePreset};

    #[test]
    fn nick_color_is_deterministic_across_calls() {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let first = theme.nick_color("alice");
        let second = theme.nick_color("alice");
        assert_eq!(first, second);
    }

    #[test]
    fn all_presets_construct_distinct_accents_and_adaptive_text() {
        let charm = Theme::from_preset(ThemePreset::Charm);
        let tokyo = Theme::from_preset(ThemePreset::Tokyo);
        let retro = Theme::from_preset(ThemePreset::Retro);
        let light = Theme::from_preset(ThemePreset::Light);
        assert_ne!(charm.accent, tokyo.accent);
        assert_ne!(tokyo.accent, retro.accent);
        assert_ne!(retro.accent, light.accent);
        assert_ne!(charm.accent, light.accent);
        for preset in ThemePreset::ALL {
            let theme = Theme::from_preset(*preset);
            assert_eq!(theme.text, ratatui::style::Color::Reset);
            assert!(
                !theme.nick_palette.contains(&theme.accent),
                "preset {} nick_palette must not collide with primary accent",
                preset.as_str()
            );
        }
    }

    #[test]
    fn monochrome_theme_uses_reset_colors_and_reversed_selection() {
        let mono = Theme::resolve(ThemePreset::Charm, true);
        assert!(mono.monochrome);
        assert_eq!(mono.accent, ratatui::style::Color::Reset);
        assert_eq!(mono.selection_bg, ratatui::style::Color::Reset);
        assert!(
            mono.selection_style()
                .add_modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        assert!(
            mono.pill_style()
                .add_modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
    }
}
