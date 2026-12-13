//! Custom `.toml` user theme registry.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use tracing::warn;

use super::{Theme, ThemePreset, parser::load_custom_theme_file};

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
        let read_dir = match fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return registry,
            Err(err) => {
                warn!(
                    path = %dir.display(),
                    error = %err,
                    "failed to read custom themes directory; using built-in themes"
                );
                return registry;
            }
        };

        let mut paths = collect_toml_paths(read_dir, dir);
        paths.sort();

        let mut custom = BTreeMap::new();
        for path in paths {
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
        let needle = name.trim();
        self.entries
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(needle))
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
        self.entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Returns all registered theme names for slash-command completion.
    #[must_use]
    pub fn theme_names(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    /// Canonicalizes a CLI `--theme` override against this registry, or warns and clears it if unknown.
    pub fn validate_cli_theme(&self, cli_theme: &mut Option<String>) {
        if let Some(raw) = cli_theme.as_deref() {
            if let Some(entry) = self.find(raw) {
                *cli_theme = Some(entry.name.clone());
            } else {
                warn!(
                    theme = raw,
                    available = %self.available_names(),
                    "unknown --theme value; ignoring CLI theme override"
                );
                *cli_theme = None;
            }
        }
    }
}

fn collect_toml_paths(read_dir: fs::ReadDir, dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in read_dir {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                let is_toml = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));
                if is_toml && path.is_file() {
                    paths.push(path);
                }
            }
            Err(err) => {
                warn!(
                    path = %dir.display(),
                    error = %err,
                    "failed to inspect entry in custom themes directory"
                );
            }
        }
    }
    paths
}
