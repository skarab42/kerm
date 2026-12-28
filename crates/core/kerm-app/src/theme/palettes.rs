//! Built-in [`ThemePalette`] constants for all 7 dark/light paired theme families.

mod classics;
mod original;

use super::{ThemePalette, ThemePreset};

impl ThemePalette {
    /// Builds a [`ThemePalette`] from a built-in [`ThemePreset`].
    #[must_use]
    pub const fn from_preset(preset: ThemePreset) -> Self {
        let (dark, light) = match preset {
            ThemePreset::Kerm | ThemePreset::KermLight => (Self::KERM, Self::KERM_LIGHT),
            ThemePreset::Laurent | ThemePreset::LaurentLight => {
                (Self::LAURENT, Self::LAURENT_LIGHT)
            }
            ThemePreset::Mono | ThemePreset::MonoLight => (Self::MONO, Self::MONO_LIGHT),
            ThemePreset::Alpine | ThemePreset::AlpineLight => (Self::ALPINE, Self::ALPINE_LIGHT),
            ThemePreset::CatppuccinMocha | ThemePreset::CatppuccinLatte => {
                (Self::CATPPUCCIN_MOCHA, Self::CATPPUCCIN_LATTE)
            }
            ThemePreset::TokyoNight | ThemePreset::TokyoDay => (Self::TOKYO_NIGHT, Self::TOKYO_DAY),
            ThemePreset::RosePine | ThemePreset::RosePineDawn => {
                (Self::ROSE_PINE, Self::ROSE_PINE_DAWN)
            }
        };
        if preset.is_light() { light } else { dark }
    }
}
