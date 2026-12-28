//! UI-agnostic custom `.toml` theme palette registry.

use std::{collections::BTreeMap, path::Path};

use tracing::warn;

use super::{ColorScheme, ThemePalette, ThemePreset, parser::load_custom_palette_file};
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

    /// Resolves `name` to `(canonical_name, ThemePalette)`, falling back to `kerm` with a
    /// warning when `name` is unknown.
    #[must_use]
    pub fn resolve(&self, name: &str) -> (String, ThemePalette) {
        self.resolve_for_scheme(name, false, None)
    }

    /// Resolves `name` to `(canonical_name, ThemePalette)` for the given automatic light/dark
    /// switching state and detected host [`ColorScheme`], falling back to `kerm` with a warning
    /// when `name` is unknown.
    ///
    /// When `auto` is `true` and `scheme` is `Some(_)`, built-in presets switch to their family
    /// counterpart matching `scheme.is_light()`, and custom `.toml` themes pair automatically
    /// using the `<name>` / `<name>-dark` ↔ `<name>-light` naming convention when a matching
    /// custom counterpart with the target `is_light` polarity exists.
    #[must_use]
    pub fn resolve_for_scheme(
        &self,
        name: &str,
        auto: bool,
        scheme: Option<ColorScheme>,
    ) -> (String, ThemePalette) {
        let (base_name, base_palette) = self.resolve_base(name);
        self.apply_scheme_to_resolved(base_name, base_palette, auto, scheme)
    }

    fn resolve_base(&self, name: &str) -> (String, ThemePalette) {
        if let Some(entry) = self.find(name) {
            return (entry.name.clone(), entry.palette);
        }
        warn!(theme = name, "unknown theme; falling back to kerm");
        (
            ThemePreset::Kerm.as_str().to_owned(),
            ThemePalette::from_preset(ThemePreset::Kerm),
        )
    }

    fn apply_scheme_to_resolved(
        &self,
        base_name: String,
        base_palette: ThemePalette,
        auto: bool,
        scheme: Option<ColorScheme>,
    ) -> (String, ThemePalette) {
        if !auto {
            return (base_name, base_palette);
        }
        let Some(scheme) = scheme else {
            return (base_name, base_palette);
        };
        if let Some(preset) = ThemePreset::parse_name(&base_name) {
            let target = preset.with_light(scheme.is_light());
            return (
                target.as_str().to_owned(),
                ThemePalette::from_preset(target),
            );
        }
        if base_palette.is_light == scheme.is_light() {
            return (base_name, base_palette);
        }
        if let Some(counterpart) = self.find_custom_counterpart(&base_name, scheme.is_light()) {
            return (counterpart.name.clone(), counterpart.palette);
        }
        (base_name, base_palette)
    }

    fn find_custom_counterpart(&self, base_name: &str, want_light: bool) -> Option<&PaletteEntry> {
        if want_light {
            let stem = base_name.strip_suffix("-dark").unwrap_or(base_name);
            let candidate = format!("{stem}-light");
            return self
                .find(&candidate)
                .filter(|entry| entry.is_custom && entry.palette.is_light);
        }
        let stem = base_name.strip_suffix("-light")?;
        self.find(stem)
            .filter(|entry| entry.is_custom && !entry.palette.is_light)
            .or_else(|| {
                let candidate = format!("{stem}-dark");
                self.find(&candidate)
                    .filter(|entry| entry.is_custom && !entry.palette.is_light)
            })
    }

    /// Returns the [`ThemePalette`] for `active_name`, falling back to `kerm` when unknown.
    #[must_use]
    pub fn active_source_palette(&self, active_name: &str) -> ThemePalette {
        self.active_source_palette_for_scheme(active_name, false, None)
    }

    /// Returns the [`ThemePalette`] for `active_name` resolved for `(auto, scheme)`, falling back
    /// to `kerm` when unknown.
    #[must_use]
    pub fn active_source_palette_for_scheme(
        &self,
        active_name: &str,
        auto: bool,
        scheme: Option<ColorScheme>,
    ) -> ThemePalette {
        let (base_name, base_palette) = self.find(active_name).map_or_else(
            || {
                (
                    ThemePreset::Kerm.as_str().to_owned(),
                    ThemePalette::from_preset(ThemePreset::Kerm),
                )
            },
            |entry| (entry.name.clone(), entry.palette),
        );
        self.apply_scheme_to_resolved(base_name, base_palette, auto, scheme)
            .1
    }

    /// Returns whether automatic light/dark switching should remain enabled after explicitly
    /// selecting `selected_name`.
    ///
    /// Keeps auto enabled when `current_auto` is `true` and either `detected` is `None` or the
    /// selected entry matches `detected`'s light/dark polarity; selecting an opposite-polarity
    /// theme disables auto so the explicit choice is preserved.
    #[must_use]
    pub fn should_keep_auto_on_select(
        &self,
        selected_name: &str,
        current_auto: bool,
        detected: Option<ColorScheme>,
    ) -> bool {
        if !current_auto {
            return false;
        }
        let Some(scheme) = detected else {
            return true;
        };
        self.find(selected_name)
            .is_some_and(|entry| entry.palette.is_light == scheme.is_light())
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
