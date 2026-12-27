//! Shared built-in UI theme presets (7 dark/light paired families) and preset helpers.

use serde::{Deserialize, Serialize};

/// Built-in UI theme presets selectable via `/theme`, `config.toml`, or frontend selectors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreset {
    /// Native `kerm` dark palette (neutral hardware slate with signature violet and brand accents).
    #[default]
    Kerm,
    /// Native `kerm` light palette (daylight hardware paper with violet and brand accents).
    KermLight,
    /// Warm vintage editorial dark palette (espresso, cream, taupe, burgundy, olive).
    Laurent,
    /// Warm vintage editorial light palette (parchment linen, espresso ink, burgundy, olive).
    LaurentLight,
    /// High-contrast Swiss editorial monochrome dark palette (charcoal with restrained steel accent).
    Mono,
    /// High-contrast Swiss editorial monochrome light palette (matte paper with restrained steel accent).
    MonoLight,
    /// Cool Swiss alpine dark palette (alpine slate, frost blue, spruce green, amber).
    Alpine,
    /// Cool Swiss alpine light palette (glacial snow, frost blue, spruce green, amber).
    AlpineLight,
    /// Catppuccin Mocha dark palette (MIT — Catppuccin).
    CatppuccinMocha,
    /// Catppuccin Latte light palette (MIT — Catppuccin).
    CatppuccinLatte,
    /// Tokyo Night dark palette (MIT — Tokyo Night).
    TokyoNight,
    /// Tokyo Day light palette (MIT — Tokyo Night).
    TokyoDay,
    /// Rosé Pine dark palette (MIT — Rosé Pine).
    RosePine,
    /// Rosé Pine Dawn light palette (MIT — Rosé Pine).
    RosePineDawn,
}

struct PresetMeta {
    name: &'static str,
    is_light: bool,
    counterpart: ThemePreset,
}

impl ThemePreset {
    /// Canonical list of all built-in theme presets, ordered by dark/light family pairs.
    pub const ALL: &[Self] = &[
        Self::Kerm,
        Self::KermLight,
        Self::Laurent,
        Self::LaurentLight,
        Self::Mono,
        Self::MonoLight,
        Self::Alpine,
        Self::AlpineLight,
        Self::CatppuccinMocha,
        Self::CatppuccinLatte,
        Self::TokyoNight,
        Self::TokyoDay,
        Self::RosePine,
        Self::RosePineDawn,
    ];

    /// Parses a preset name case-insensitively (e.g. `kerm`, `kerm-light`, `tokyo-night`).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        parse_preset_name(Self::ALL, Self::as_str, raw)
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub fn available_names() -> String {
        join_preset_names(Self::ALL, Self::as_str)
    }

    const fn meta(self) -> PresetMeta {
        const fn entry(name: &'static str, is_light: bool, counterpart: ThemePreset) -> PresetMeta {
            PresetMeta {
                name,
                is_light,
                counterpart,
            }
        }
        match self {
            Self::Kerm => entry("kerm", false, Self::KermLight),
            Self::KermLight => entry("kerm-light", true, Self::Kerm),
            Self::Laurent => entry("laurent", false, Self::LaurentLight),
            Self::LaurentLight => entry("laurent-light", true, Self::Laurent),
            Self::Mono => entry("mono", false, Self::MonoLight),
            Self::MonoLight => entry("mono-light", true, Self::Mono),
            Self::Alpine => entry("alpine", false, Self::AlpineLight),
            Self::AlpineLight => entry("alpine-light", true, Self::Alpine),
            Self::CatppuccinMocha => entry("catppuccin-mocha", false, Self::CatppuccinLatte),
            Self::CatppuccinLatte => entry("catppuccin-latte", true, Self::CatppuccinMocha),
            Self::TokyoNight => entry("tokyo-night", false, Self::TokyoDay),
            Self::TokyoDay => entry("tokyo-day", true, Self::TokyoNight),
            Self::RosePine => entry("rose-pine", false, Self::RosePineDawn),
            Self::RosePineDawn => entry("rose-pine-dawn", true, Self::RosePine),
        }
    }

    /// Returns the canonical lowercase kebab-case identifier for this preset.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.meta().name
    }

    /// Returns `true` for light/daylight presets and `false` for dark presets.
    #[must_use]
    pub const fn is_light(self) -> bool {
        self.meta().is_light
    }

    /// Returns the opposite-polarity counterpart within the same theme family.
    #[must_use]
    pub const fn counterpart(self) -> Self {
        self.meta().counterpart
    }

    /// Returns either `self` or its family counterpart matching the requested light/dark polarity.
    #[must_use]
    pub const fn with_light(self, is_light: bool) -> Self {
        if self.is_light() == is_light {
            self
        } else {
            self.counterpart()
        }
    }
}

/// Case-insensitively matches `raw` against a slice of named presets.
#[must_use]
pub fn parse_preset_name<T: Copy>(
    all: &[T],
    name_of: fn(T) -> &'static str,
    raw: &str,
) -> Option<T> {
    let needle = raw.trim();
    all.iter()
        .copied()
        .find(|&preset| name_of(preset).eq_ignore_ascii_case(needle))
}

/// Formats a comma-separated list of preset names.
#[must_use]
pub fn join_preset_names<T: Copy>(all: &[T], name_of: fn(T) -> &'static str) -> String {
    all.iter()
        .copied()
        .map(name_of)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Wraps `current + delta` modulo `len` using Euclidean remainder, returning `None` if `len == 0`.
#[must_use]
pub fn wrap_index(current: usize, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let next = (current.cast_signed() + delta).rem_euclid(len.cast_signed());
    usize::try_from(next).ok()
}

/// Clamps `current + delta` within `0..len`, returning `None` if `len == 0`.
#[must_use]
pub const fn clamp_index(current: usize, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    let next = if delta >= 0 {
        current.saturating_add(delta.unsigned_abs())
    } else {
        current.saturating_sub(delta.unsigned_abs())
    };
    Some(if next > last { last } else { next })
}

#[cfg(test)]
mod tests {
    use super::{ThemePreset, clamp_index, join_preset_names, wrap_index};

    #[test]
    fn theme_preset_parse_pairing_and_available_names() {
        assert_eq!(ThemePreset::default(), ThemePreset::Kerm);
        assert_eq!(ThemePreset::ALL.len(), 14);
        assert_eq!(ThemePreset::parse_name("kerm"), Some(ThemePreset::Kerm));
        assert_eq!(
            ThemePreset::parse_name("  TOKYO-NIGHT "),
            Some(ThemePreset::TokyoNight)
        );
        assert_eq!(
            ThemePreset::parse_name("Laurent-Light"),
            Some(ThemePreset::LaurentLight)
        );
        assert_eq!(
            ThemePreset::parse_name("ROSE-PINE-DAWN"),
            Some(ThemePreset::RosePineDawn)
        );
        assert_eq!(ThemePreset::parse_name("unknown"), None);
        assert_eq!(
            ThemePreset::available_names(),
            "kerm, kerm-light, laurent, laurent-light, mono, mono-light, alpine, alpine-light, catppuccin-mocha, catppuccin-latte, tokyo-night, tokyo-day, rose-pine, rose-pine-dawn"
        );
        for &preset in ThemePreset::ALL {
            assert_eq!(ThemePreset::parse_name(preset.as_str()), Some(preset));
            assert_eq!(preset.counterpart().counterpart(), preset);
            assert_ne!(preset.counterpart().is_light(), preset.is_light());
            assert!(preset.with_light(true).is_light());
            assert!(!preset.with_light(false).is_light());
        }
    }

    #[test]
    fn join_preset_names_formats_empty_and_non_empty_slices() {
        assert_eq!(
            join_preset_names::<ThemePreset>(&[], ThemePreset::as_str),
            ""
        );
        assert_eq!(
            join_preset_names(
                &[ThemePreset::Kerm, ThemePreset::KermLight],
                ThemePreset::as_str
            ),
            "kerm, kerm-light"
        );
    }

    #[test]
    fn wrap_index_handles_empty_positive_and_negative_deltas() {
        assert_eq!(wrap_index(0, 1, 0), None);
        assert_eq!(wrap_index(1, 1, 4), Some(2));
        assert_eq!(wrap_index(3, 2, 4), Some(1));
        assert_eq!(wrap_index(0, -1, 4), Some(3));
        assert_eq!(wrap_index(1, -6, 4), Some(3));
    }

    #[test]
    fn clamp_index_handles_empty_single_bounds_and_extreme_deltas() {
        // Empty collection always returns None.
        assert_eq!(clamp_index(0, 0, 0), None);
        assert_eq!(clamp_index(0, 1, 0), None);
        assert_eq!(clamp_index(0, -1, 0), None);

        // Single element always clamps to 0.
        assert_eq!(clamp_index(0, 0, 1), Some(0));
        assert_eq!(clamp_index(0, 1, 1), Some(0));
        assert_eq!(clamp_index(0, -1, 1), Some(0));

        // Normal movement within bounds.
        assert_eq!(clamp_index(1, 1, 4), Some(2));
        assert_eq!(clamp_index(2, -1, 4), Some(1));
        assert_eq!(clamp_index(2, 0, 4), Some(2));

        // Clamping at lower and upper bounds.
        assert_eq!(clamp_index(0, -1, 4), Some(0));
        assert_eq!(clamp_index(1, -6, 4), Some(0));
        assert_eq!(clamp_index(3, 1, 4), Some(3));
        assert_eq!(clamp_index(2, 5, 4), Some(3));

        // Extreme isize deltas and overflow/underflow boundaries.
        assert_eq!(clamp_index(2, isize::MIN, 4), Some(0));
        assert_eq!(clamp_index(2, isize::MAX, 4), Some(3));
        assert_eq!(clamp_index(usize::MAX, isize::MAX, 4), Some(3));
        assert_eq!(clamp_index(0, isize::MIN, 4), Some(0));
    }
}
