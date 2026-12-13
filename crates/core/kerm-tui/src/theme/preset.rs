//! Built-in UI theme presets selectable via `--theme` or `/theme`.

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// Built-in UI theme presets selectable via `--theme` or `/theme`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreset {
    /// Charmbracelet-inspired palette with soft lavender, cyan, mint, and coral accents.
    #[default]
    Charm,
    /// Tokyo Night-inspired palette (indigo, cyan, peach, soft rose).
    Tokyo,
    /// Warm vintage palette (cream, beige, taupe, burgundy, olive).
    Laurent,
    /// High-contrast daylight palette tuned for light terminal backgrounds.
    Light,
}

impl ThemePreset {
    /// Canonical list of all built-in theme presets.
    pub const ALL: &[Self] = &[Self::Charm, Self::Tokyo, Self::Laurent, Self::Light];

    /// Parses a preset name case-insensitively (`charm`, `tokyo`, `laurent`, `light`).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        crate::keymap::preset::parse_preset_name(Self::ALL, Self::as_str, raw)
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub fn available_names() -> String {
        crate::keymap::preset::join_preset_names(Self::ALL, Self::as_str)
    }

    /// Returns the canonical lowercase identifier for this preset.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Charm => "charm",
            Self::Tokyo => "tokyo",
            Self::Laurent => "laurent",
            Self::Light => "light",
        }
    }
}
