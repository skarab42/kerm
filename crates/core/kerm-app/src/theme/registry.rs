//! UI-agnostic custom `.toml` theme palette registry.

use std::{collections::BTreeMap, path::Path};

use tracing::warn;

use super::{ThemePalette, ThemePreset, parser::load_custom_palette_file};
use crate::custom_file::{
    NamedEntry, collect_sorted_toml_paths, entry_names, find_named, join_entry_names,
};

impl NamedEntry for PaletteEntry {
    fn entry_name(&self) -> &str {
        &self.name
    }
}

/// A single selectable UI theme entry (either built-in or loaded from a user `.toml` file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Canonical lowercase identifier (preset name or lowercase `.toml` file stem).
    pub name: String,
    /// Resolved UI-agnostic color palette for this theme.
    pub palette: ThemePalette,
    /// `true` when loaded from `<config_dir>/kerm/themes/<name>.toml`.
    pub is_custom: bool,
}

/// Registry of built-in presets and user-defined `.toml` UI theme palettes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteRegistry {
    entries: Vec<PaletteEntry>,
}

impl Default for PaletteRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl PaletteRegistry {
    /// Builds a registry containing only the built-in [`ThemePreset`] entries.
    #[must_use]
    pub fn builtin() -> Self {
        let entries = ThemePreset::ALL
            .iter()
            .map(|&preset| PaletteEntry {
                name: preset.as_str().to_owned(),
                palette: ThemePalette::from_preset(preset),
                is_custom: false,
            })
            .collect();
        Self { entries }
    }

    /// Loads built-in presets plus valid `*.toml` custom themes from `dir`.
    ///
    /// Missing directories return built-ins only. Unreadable files, malformed TOML, invalid color
    /// strings, or reserved/invalid filenames are logged via `tracing::warn!` and skipped cleanly.
    #[must_use]
    pub fn load_from_dir(dir: &Path) -> Self {
        let mut registry = Self::builtin();
        let mut custom = BTreeMap::new();
        for path in collect_sorted_toml_paths(dir, "theme") {
            load_custom_palette_file(&path, &mut custom);
        }

        for (name, palette) in custom {
            registry.entries.push(PaletteEntry {
                name,
                palette,
                is_custom: true,
            });
        }
        registry
    }

    /// Returns all registered palettes (built-ins first, then custom themes sorted alphabetically).
    #[must_use]
    pub fn entries(&self) -> &[PaletteEntry] {
        &self.entries
    }

    /// Returns the number of loaded custom themes.
    #[must_use]
    pub fn custom_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_custom).count()
    }

    /// Finds a registered theme by name (case-insensitive, trimmed).
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&PaletteEntry> {
        find_named(&self.entries, name)
    }

    /// Resolves `name` to `(canonical_name, ThemePalette)`, falling back to `charm` with a
    /// warning when `name` is unknown.
    #[must_use]
    pub fn resolve(&self, name: &str) -> (String, ThemePalette) {
        if let Some(entry) = self.find(name) {
            return (entry.name.clone(), entry.palette);
        }
        warn!(theme = name, "unknown theme; falling back to charm");
        (
            ThemePreset::Charm.as_str().to_owned(),
            ThemePalette::from_preset(ThemePreset::Charm),
        )
    }

    /// Returns the [`ThemePalette`] for `active_name`, falling back to `charm` when unknown.
    #[must_use]
    pub fn active_source_palette(&self, active_name: &str) -> ThemePalette {
        self.find(active_name).map_or_else(
            || ThemePalette::from_preset(ThemePreset::Charm),
            |entry| entry.palette,
        )
    }

    /// Returns a comma-separated list of all registered theme names.
    #[must_use]
    pub fn available_names(&self) -> String {
        join_entry_names(&self.entries)
    }

    /// Returns all registered theme names for slash-command completion.
    #[must_use]
    pub fn theme_names(&self) -> Vec<&str> {
        entry_names(&self.entries)
    }
}
