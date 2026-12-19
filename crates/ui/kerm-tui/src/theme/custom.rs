//! Ratatui adapter over [`kerm_app::theme::PaletteRegistry`].

use std::path::Path;

use kerm_app::theme::{PaletteRegistry, ThemePalette};

use super::Theme;
use crate::custom_file::{
    NamedEntry, entry_names, find_named, join_entry_names, validate_cli_named,
};

impl NamedEntry for ThemeEntry {
    fn entry_name(&self) -> &str {
        &self.name
    }
}

/// A single selectable Ratatui UI theme entry (either built-in or loaded from a user `.toml` file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEntry {
    /// Canonical lowercase identifier (preset name or lowercase `.toml` file stem).
    pub name: String,
    /// Resolved Ratatui color palette for this theme.
    pub theme: Theme,
    /// Underlying UI-agnostic color palette (preserves `is_light`, `surface_bg`, `surface_fg`).
    pub palette: ThemePalette,
    /// `true` when loaded from `<config_dir>/kerm/themes/<name>.toml`.
    pub is_custom: bool,
}

/// Registry of built-in presets and user-defined `.toml` UI themes adapted for Ratatui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeRegistry {
    palettes: PaletteRegistry,
    entries: Vec<ThemeEntry>,
}

impl Default for ThemeRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl From<PaletteRegistry> for ThemeRegistry {
    fn from(palettes: PaletteRegistry) -> Self {
        Self::from_palette_registry(palettes)
    }
}

impl ThemeRegistry {
    /// Adapts a UI-agnostic [`PaletteRegistry`] into a Ratatui [`ThemeRegistry`].
    #[must_use]
    pub fn from_palette_registry(palettes: PaletteRegistry) -> Self {
        let entries = palettes
            .entries()
            .iter()
            .map(|entry| ThemeEntry {
                name: entry.name.clone(),
                theme: Theme::from_palette(entry.palette),
                palette: entry.palette,
                is_custom: entry.is_custom,
            })
            .collect();
        Self { palettes, entries }
    }

    /// Builds a registry containing only the built-in [`kerm_app::ThemePreset`] entries.
    #[must_use]
    pub fn builtin() -> Self {
        Self::from_palette_registry(PaletteRegistry::builtin())
    }

    /// Loads built-in presets plus valid `*.toml` custom themes from `dir`.
    #[must_use]
    pub fn load_from_dir(dir: &Path) -> Self {
        Self::from_palette_registry(PaletteRegistry::load_from_dir(dir))
    }

    /// Returns the underlying UI-agnostic [`PaletteRegistry`].
    #[must_use]
    pub const fn as_palette_registry(&self) -> &PaletteRegistry {
        &self.palettes
    }

    /// Returns all registered themes (built-ins first, then custom themes sorted alphabetically).
    #[must_use]
    pub fn entries(&self) -> &[ThemeEntry] {
        &self.entries
    }

    /// Returns the number of loaded custom themes.
    #[must_use]
    pub fn custom_count(&self) -> usize {
        self.palettes.custom_count()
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
        let (canonical, palette) = self.palettes.resolve(name);
        let theme = if no_color {
            Theme::monochrome()
        } else {
            Theme::from_palette(palette)
        };
        (canonical, theme)
    }

    /// Returns the unmasked UI-agnostic [`ThemePalette`] for `active_name` (unaffected by
    /// `NO_COLOR`), falling back to `charm` when unknown.
    #[must_use]
    pub fn active_source_palette(&self, active_name: &str) -> ThemePalette {
        self.palettes.active_source_palette(active_name)
    }

    /// Returns the unmasked Ratatui [`Theme`] for `active_name` (unaffected by `NO_COLOR`),
    /// falling back to `charm` when unknown.
    #[must_use]
    pub fn active_source_theme(&self, active_name: &str) -> Theme {
        Theme::from_palette(self.active_source_palette(active_name))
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
