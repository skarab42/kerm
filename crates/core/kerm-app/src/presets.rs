//! Shared built-in UI theme and keybinding presets (`charm`/`tokyo`/`laurent`/`light`,
//! `default`/`vim`/`vscode`).

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// Built-in UI theme presets selectable via `--theme`, `/theme`, or `config.toml`.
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

/// Built-in keybinding presets selectable via `--keymap`, `/keymap`, or `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeymapPreset {
    /// Balanced default bindings (arrows + Vim `j`/`k`/`h`/`l` navigation, `Ctrl+C` quit).
    #[default]
    Default,
    /// Vim-first bindings (`k`/`j`/`h`/`l`, `Ctrl+U`/`Ctrl+D`, `g g`/`{`, `G`/`}`).
    Vim,
    /// VS Code / IDE-style bindings (arrow navigation, `Ctrl+C`/`Ctrl+Q` quit, no single-letter nav).
    Vscode,
}

impl KeymapPreset {
    /// Canonical list of all built-in keymap presets.
    pub const ALL: &[Self] = &[Self::Default, Self::Vim, Self::Vscode];

    /// Parses a preset name case-insensitively (`default`, `vim`, `vscode`).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        parse_preset_name(Self::ALL, Self::as_str, raw)
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub fn available_names() -> String {
        join_preset_names(Self::ALL, Self::as_str)
    }

    const fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::Default => ("default", "Default"),
            Self::Vim => ("vim", "Vim"),
            Self::Vscode => ("vscode", "VS Code"),
        }
    }

    /// Returns the canonical lowercase identifier for this preset.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.meta().0
    }

    /// Returns a human-friendly display label for this preset.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        self.meta().1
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

#[cfg(test)]
mod tests {
    use super::{KeymapPreset, ThemePreset, join_preset_names, wrap_index};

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
    fn keymap_preset_parse_display_and_available_names() {
        assert_eq!(
            KeymapPreset::parse_name("default"),
            Some(KeymapPreset::Default)
        );
        assert_eq!(KeymapPreset::parse_name(" Vim "), Some(KeymapPreset::Vim));
        assert_eq!(
            KeymapPreset::parse_name("VSCODE"),
            Some(KeymapPreset::Vscode)
        );
        assert_eq!(KeymapPreset::parse_name("emacs"), None);

        assert_eq!(KeymapPreset::Default.display_name(), "Default");
        assert_eq!(KeymapPreset::Vim.display_name(), "Vim");
        assert_eq!(KeymapPreset::Vscode.display_name(), "VS Code");
        assert_eq!(KeymapPreset::available_names(), "default, vim, vscode");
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
}
