//! Shared built-in UI theme presets (`charm`/`tokyo`/`laurent`/`light`) and preset helpers.

use serde::{Deserialize, Serialize};

/// Built-in UI theme presets selectable via `/theme`, `config.toml`, or frontend selectors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreset {
    /// Charmbracelet-inspired palette with soft lavender, cyan, mint, and coral accents.
    #[default]
    Charm,
    /// Tokyo Night-inspired palette (indigo, cyan, peach, soft rose).
    Tokyo,
    /// Warm vintage palette (cream, beige, taupe, burgundy, olive).
    Laurent,
    /// High-contrast daylight palette tuned for light backgrounds.
    Light,
}

impl ThemePreset {
    /// Canonical list of all built-in theme presets.
    pub const ALL: &[Self] = &[Self::Charm, Self::Tokyo, Self::Laurent, Self::Light];

    /// Parses a preset name case-insensitively (`charm`, `tokyo`, `laurent`, `light`).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        parse_preset_name(Self::ALL, Self::as_str, raw)
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub fn available_names() -> String {
        join_preset_names(Self::ALL, Self::as_str)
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
    fn theme_preset_parse_and_available_names() {
        assert_eq!(ThemePreset::parse_name("charm"), Some(ThemePreset::Charm));
        assert_eq!(
            ThemePreset::parse_name("  TOKYO "),
            Some(ThemePreset::Tokyo)
        );
        assert_eq!(
            ThemePreset::parse_name("Laurent"),
            Some(ThemePreset::Laurent)
        );
        assert_eq!(ThemePreset::parse_name("LIGHT"), Some(ThemePreset::Light));
        assert_eq!(ThemePreset::parse_name("unknown"), None);
        assert_eq!(
            ThemePreset::available_names(),
            "charm, tokyo, laurent, light"
        );
    }

    #[test]
    fn join_preset_names_formats_empty_and_non_empty_slices() {
        assert_eq!(
            join_preset_names::<ThemePreset>(&[], ThemePreset::as_str),
            ""
        );
        assert_eq!(
            join_preset_names(
                &[ThemePreset::Charm, ThemePreset::Light],
                ThemePreset::as_str
            ),
            "charm, light"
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
