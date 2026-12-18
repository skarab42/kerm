//! Custom `.toml` user theme registry.

use std::{collections::BTreeMap, path::Path};

use tracing::warn;

use super::{Theme, ThemePreset, parser::load_custom_theme_file};
use crate::custom_file::{
    NamedEntry, collect_sorted_toml_paths, entry_names, find_named, join_entry_names,
    validate_cli_named,
};

impl NamedEntry for ThemeEntry {
    fn entry_name(&self) -> &str {
        &self.name
    }
}

/// A single selectable UI theme entry (either built-in or loaded from a user `.toml` file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEntry {
    /// Canonical lowercase identifier (preset name or lowercase `.toml` file stem).
    pub name: String,
    /// Resolved color palette for this theme.
    pub theme: Theme,
    /// `true` when loaded from `<config_dir>/kerm/themes/<name>.toml`.
    pub is_custom: bool,
}

/// Registry of built-in presets and user-defined `.toml` UI themes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeRegistry {
    entries: Vec<ThemeEntry>,
}

impl Default for ThemeRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl ThemeRegistry {
    /// Builds a registry containing only the built-in [`ThemePreset`] entries.
    #[must_use]
    pub fn builtin() -> Self {
        let entries = ThemePreset::ALL
            .iter()
            .map(|&preset| ThemeEntry {
                name: preset.as_str().to_owned(),
                theme: Theme::from_preset(preset),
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
            load_custom_theme_file(&path, &mut custom);
        }

        for (name, theme) in custom {
            registry.entries.push(ThemeEntry {
                name,
                theme,
                is_custom: true,
            });
        }
        registry
    }

    /// Returns all registered themes (built-ins first, then custom themes sorted alphabetically).
    #[must_use]
    pub fn entries(&self) -> &[ThemeEntry] {
        &self.entries
    }

    /// Returns the number of loaded custom themes.
    #[must_use]
    pub fn custom_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_custom).count()
    }

    /// Finds a registered theme by name (case-insensitive, trimmed).
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&ThemeEntry> {
        find_named(&self.entries, name)
    }

    /// Resolves `name` to `(canonical_name, Theme)`, honoring `no_color` and falling back to
    /// `charm` with a warning when `name` is unknown.
    #[must_use]
    pub fn resolve(&self, name: &str, no_color: bool) -> (String, Theme) {
        if let Some(entry) = self.find(name) {
            let theme = if no_color {
                Theme::monochrome()
            } else {
                entry.theme
            };
            return (entry.name.clone(), theme);
        }
        warn!(theme = name, "unknown theme; falling back to charm");
        (
            ThemePreset::Charm.as_str().to_owned(),
            Theme::resolve(ThemePreset::Charm, no_color),
        )
    }

    /// Returns the unmasked [`Theme`] for `active_name` (unaffected by `NO_COLOR`),
    /// falling back to the internal `charm` default when `active_name` is unknown.
    #[must_use]
    pub fn active_source_theme(&self, active_name: &str) -> Theme {
        self.find(active_name).map_or_else(
            || Theme::from_preset(ThemePreset::Charm),
            |entry| entry.theme,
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

    /// Canonicalizes a CLI `--theme` override against this registry, or warns and clears it if unknown.
    pub fn validate_cli_theme(&self, cli_theme: &mut Option<String>) {
        validate_cli_named(&self.entries, cli_theme, "--theme");
    }
}
