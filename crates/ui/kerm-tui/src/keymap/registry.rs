//! Custom `.toml` user keymap registry (`<config_dir>/kerm/keymaps/<name>.toml`).

use std::{collections::BTreeMap, path::Path, sync::OnceLock};

use tracing::warn;

use super::{
    KeymapPreset,
    file::{KeymapFile, normalize_custom_keymap_name},
};
use crate::custom_file::{
    NamedEntry, collect_sorted_toml_paths, entry_names, find_named, join_entry_names,
    read_custom_toml_entry, validate_cli_named,
};

impl NamedEntry for KeymapEntry {
    fn entry_name(&self) -> &str {
        &self.name
    }
}

/// A single selectable keymap entry (either a pure built-in preset or a custom `.toml` file).
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapEntry {
    /// Canonical lowercase identifier (preset name or lowercase `.toml` file stem).
    pub name: String,
    /// Human-readable display label (e.g. `"Default"`, `"Vim"`, `"VS Code"`, or custom stem).
    pub display_name: String,
    /// Base built-in preset inherited by this entry.
    pub base: KeymapPreset,
    /// Parsed override file (always empty for built-in entries).
    pub file: KeymapFile,
    /// `true` when loaded from `<config_dir>/kerm/keymaps/<name>.toml`.
    pub is_custom: bool,
}

/// Registry of built-in keymap presets and user-defined `.toml` keymaps.
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapRegistry {
    entries: Vec<KeymapEntry>,
}

impl Default for KeymapRegistry {
    fn default() -> Self {
        Self::built_in()
    }
}

impl KeymapRegistry {
    /// Builds a registry containing only the pure built-in [`KeymapPreset`] entries.
    #[must_use]
    pub fn built_in() -> Self {
        let entries = KeymapPreset::ALL
            .iter()
            .map(|&preset| KeymapEntry {
                name: preset.as_str().to_owned(),
                display_name: preset.display_name().to_owned(),
                base: preset,
                file: KeymapFile::default(),
                is_custom: false,
            })
            .collect();
        Self { entries }
    }

    /// Loads built-in presets plus valid `*.toml` custom keymaps from `dir`.
    ///
    /// Missing directories return built-ins only. Unreadable files, malformed TOML, or
    /// reserved/invalid filenames are logged via `tracing::warn!` and skipped cleanly.
    #[must_use]
    pub fn load_from_dir(dir: &Path) -> Self {
        let mut registry = Self::built_in();
        let mut custom = BTreeMap::new();
        for path in collect_sorted_toml_paths(dir, "keymap") {
            load_custom_keymap_file(&path, &mut custom);
        }

        for (name, file) in custom {
            let base = file.base();
            registry.entries.push(KeymapEntry {
                display_name: name.clone(),
                name,
                base,
                file,
                is_custom: true,
            });
        }
        registry
    }

    /// Returns all registered keymaps (built-ins first, then custom keymaps sorted alphabetically).
    #[must_use]
    pub fn entries(&self) -> &[KeymapEntry] {
        &self.entries
    }

    /// Returns all registered keymap names for slash-command completion.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        entry_names(&self.entries)
    }

    /// Returns the number of loaded custom keymaps.
    #[must_use]
    pub fn custom_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_custom).count()
    }

    /// Finds a registered keymap by name (case-insensitive, trimmed).
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&KeymapEntry> {
        find_named(&self.entries, name)
    }

    /// Resolves `name` to `(base_preset, &KeymapFile)`, falling back to
    /// `(KeymapPreset::Default, empty)` with a warning when `name` is unknown.
    #[must_use]
    pub fn resolve(&self, name: &str) -> (KeymapPreset, &KeymapFile) {
        if let Some(entry) = self.find(name) {
            return (entry.base, &entry.file);
        }
        warn!(keymap = name, "unknown keymap; falling back to default");
        (KeymapPreset::Default, empty_keymap_file())
    }

    /// Resolves `name` to `(canonical_name, base_preset, &KeymapFile)`, falling back to
    /// `("default", KeymapPreset::Default, empty)` with a warning when `name` is unknown.
    #[must_use]
    pub fn resolve_named(&self, name: &str) -> (String, KeymapPreset, &KeymapFile) {
        if let Some(entry) = self.find(name) {
            return (entry.name.clone(), entry.base, &entry.file);
        }
        warn!(keymap = name, "unknown keymap; falling back to default");
        (
            KeymapPreset::Default.as_str().to_owned(),
            KeymapPreset::Default,
            empty_keymap_file(),
        )
    }

    /// Returns a comma-separated list of all registered keymap names.
    #[must_use]
    pub fn available_names(&self) -> String {
        join_entry_names(&self.entries)
    }

    /// Canonicalizes a CLI `--keymap` override against this registry, or warns and clears it if unknown.
    pub fn validate_cli_keymap(&self, cli_keymap: &mut Option<String>) {
        validate_cli_named(&self.entries, cli_keymap, "--keymap");
    }
}

fn empty_keymap_file() -> &'static KeymapFile {
    static EMPTY: OnceLock<KeymapFile> = OnceLock::new();
    EMPTY.get_or_init(KeymapFile::default)
}

fn load_custom_keymap_file(path: &Path, custom: &mut BTreeMap<String, KeymapFile>) {
    let Some((name, raw)) =
        read_custom_toml_entry(path, custom, normalize_custom_keymap_name, "keymap")
    else {
        return;
    };
    match toml::from_str::<toml::Table>(&raw) {
        Ok(table) => {
            custom.insert(name, KeymapFile::from_table(table));
        }
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                error = %err,
                "malformed custom keymap TOML; skipping"
            );
        }
    }
}
