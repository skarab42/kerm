//! Loading, command-arg parsing, and name validation for `<config_dir>/kerm/keymaps/<name>.toml`.

use std::{collections::BTreeMap, fs, io, path::Path};

use serde::Deserialize;
use tracing::warn;

use super::{
    CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction, KeymapPreset,
    registry::KeymapRegistry,
};
use crate::custom_file::{RawCustomCommandArg, normalize_custom_name, parse_custom_command_arg};

/// Reserved subcommand names that custom `.toml` keymaps cannot shadow.
const RESERVED_KEYMAP_SUBCOMMANDS: &[&str] = &["new", "edit", "reload", "update"];

/// TOML value representing either a single key spec string or a list of key spec strings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum KeySpec {
    /// A single key sequence (e.g. `"Ctrl+K"`).
    Single(String),
    /// Zero or more key sequences (e.g. `["Up", "k"]`, or `[]` to unbind).
    Multiple(Vec<String>),
}

impl KeySpec {
    /// Converts this spec into its ordered list of key sequence strings.
    #[must_use]
    pub fn into_vec(self) -> Vec<String> {
        match self {
            Self::Single(s) => vec![s],
            Self::Multiple(list) => list,
        }
    }
}

/// Parsed user keybinding override file (`<config_dir>/kerm/keymaps/<name>.toml`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeymapFile {
    table: toml::Table,
}

impl KeymapFile {
    /// Wraps an already-parsed TOML table into a [`KeymapFile`].
    #[must_use]
    pub(crate) const fn from_table(table: toml::Table) -> Self {
        Self { table }
    }

    /// Loads a custom keymap `.toml` file from `path`, returning an empty file if missing or malformed.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                warn!(
                    filename = %kerm_core::log_filename(path),
                    error = %err,
                    "failed to read custom keymap; using preset defaults"
                );
                return Self::default();
            }
        };
        Self::parse_toml(&raw)
    }

    /// Parses raw TOML text into a [`KeymapFile`], logging a warning and returning empty on error.
    #[must_use]
    pub fn parse_toml(raw: &str) -> Self {
        match toml::from_str::<toml::Table>(raw) {
            Ok(table) => Self { table },
            Err(err) => {
                warn!(error = %err, "malformed custom keymap TOML; using preset defaults");
                Self::default()
            }
        }
    }

    /// Returns the base [`KeymapPreset`] declared by top-level `base = "<preset>"`,
    /// defaulting to [`KeymapPreset::Default`] (with a warning if an invalid value was specified).
    #[must_use]
    pub fn base(&self) -> KeymapPreset {
        let Some(val) = self.table.get("base") else {
            return KeymapPreset::Default;
        };
        if let Some(preset) = val.as_str().and_then(KeymapPreset::parse_name) {
            return preset;
        }
        warn!(
            value = %val,
            "invalid base preset in custom keymap; falling back to default"
        );
        KeymapPreset::Default
    }

    /// Returns `true` if no `[<app>.<section>]` table contains any active action overrides.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.table.values().any(|app_val| {
            app_val.as_table().is_some_and(|app_tbl| {
                app_tbl
                    .values()
                    .any(|sec_val| sec_val.as_table().is_some_and(|sec| !sec.is_empty()))
            })
        })
    }

    /// Extracts raw `(action_name -> key_specs)` overrides from `[<app>.<section>]`.
    #[must_use]
    pub fn section_overrides(&self, app: &str, section: &str) -> BTreeMap<String, Vec<String>> {
        let Some(entries) = self
            .table
            .get(app)
            .and_then(toml::Value::as_table)
            .and_then(|t| t.get(section))
            .and_then(toml::Value::as_table)
        else {
            return BTreeMap::new();
        };

        let mut out = BTreeMap::new();
        for (action_name, val) in entries {
            match val.clone().try_into::<KeySpec>() {
                Ok(spec) => {
                    out.insert(action_name.clone(), spec.into_vec());
                }
                Err(err) => {
                    warn!(
                        app,
                        section,
                        action = action_name.as_str(),
                        error = %err,
                        "ignoring invalid custom keymap entry"
                    );
                }
            }
        }
        out
    }

    /// Extracts typed overrides from `[<app>.<section>]`, logging unknown action names.
    #[must_use]
    pub fn typed_section_overrides<A: Ord>(
        &self,
        app: &str,
        section: &str,
        parse_action: impl Fn(&str) -> Option<A>,
    ) -> BTreeMap<A, Vec<String>> {
        let mut out = BTreeMap::new();
        for (name, specs) in self.section_overrides(app, section) {
            if let Some(action) = parse_action(&name) {
                out.insert(action, specs);
            } else {
                warn!(
                    app,
                    section,
                    action = name.as_str(),
                    "ignoring unknown action in custom keymap"
                );
            }
        }
        out
    }

    /// Returns typed overrides from `[common.global]`.
    #[must_use]
    pub fn common_global_overrides(&self) -> BTreeMap<CommonGlobalAction, Vec<String>> {
        self.typed_section_overrides("common", "global", CommonGlobalAction::parse_name)
    }

    /// Returns typed overrides from `[common.nav]`.
    #[must_use]
    pub fn common_nav_overrides(&self) -> BTreeMap<CommonNavAction, Vec<String>> {
        self.typed_section_overrides("common", "nav", CommonNavAction::parse_name)
    }

    /// Returns typed overrides from `[common.composer]`.
    #[must_use]
    pub fn common_composer_overrides(&self) -> BTreeMap<CommonComposerAction, Vec<String>> {
        self.typed_section_overrides("common", "composer", CommonComposerAction::parse_name)
    }

    /// Returns typed overrides from `[common.modal]`.
    #[must_use]
    pub fn common_modal_overrides(&self) -> BTreeMap<CommonModalAction, Vec<String>> {
        self.typed_section_overrides("common", "modal", CommonModalAction::parse_name)
    }
}

/// Parsed intent of a `/keymap [arg]` slash-command argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeymapCommandArg<'a> {
    /// No argument: open the interactive keymap picker.
    Picker,
    /// `reload`: reload custom `.toml` keymaps from disk.
    Reload,
    /// `new [name]`: scaffold a new custom keymap `.toml` file (`None` when `<name>` was omitted).
    New(Option<&'a str>),
    /// `edit [name]`: open an existing custom keymap `.toml` file (`None` targets the active custom keymap).
    Edit(Option<&'a str>),
    /// `update [name]`: non-destructively append newly added actions/sections (`None` targets the active custom keymap).
    Update(Option<&'a str>),
    /// `<name>`: switch to a built-in or custom keymap by name.
    Select(&'a str),
}

/// Error returned when resolving the target custom keymap for `/keymap edit [name]` or `/keymap update [name]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeymapTargetError<'a> {
    /// Target name was omitted while a built-in preset is active.
    BuiltInActive,
    /// Explicit `[name]` refers to a built-in preset (e.g. `vim`).
    BuiltInExplicit(&'a str),
    /// Explicit `[name]` is invalid or reserved.
    InvalidName(&'a str),
}

/// Parses the trimmed argument tail of a `/keymap` slash command.
#[must_use]
pub fn parse_keymap_command_arg(raw: &str) -> KeymapCommandArg<'_> {
    match parse_custom_command_arg(raw, true) {
        RawCustomCommandArg::Picker => KeymapCommandArg::Picker,
        RawCustomCommandArg::Reload => KeymapCommandArg::Reload,
        RawCustomCommandArg::New(arg) => KeymapCommandArg::New(arg),
        RawCustomCommandArg::Edit(arg) => KeymapCommandArg::Edit(arg),
        RawCustomCommandArg::Update(arg) => KeymapCommandArg::Update(arg),
        RawCustomCommandArg::Select(name) => KeymapCommandArg::Select(name),
    }
}

/// Validates and normalizes a custom keymap file stem to lowercase.
///
/// Rejects empty names, leading dots, path traversal, forbidden filename characters,
/// whitespace/control characters, non-single-component paths, built-in preset names, and
/// reserved subcommand names (`new`, `edit`, `reload`, `update`).
#[must_use]
pub fn normalize_custom_keymap_name(raw: &str) -> Option<String> {
    normalize_custom_name(raw, RESERVED_KEYMAP_SUBCOMMANDS, |lower| {
        KeymapPreset::parse_name(lower).is_some()
    })
}

/// Resolves the canonical custom keymap name for `/keymap edit [explicit]` or `/keymap update [explicit]`.
///
/// # Errors
///
/// Returns:
/// - [`KeymapTargetError::BuiltInActive`] when `explicit` is `None` and `active_name` is not a custom keymap,
/// - [`KeymapTargetError::BuiltInExplicit`] when `explicit` names a built-in preset (e.g. `vim`),
/// - [`KeymapTargetError::InvalidName`] when `explicit` is invalid or reserved.
pub fn resolve_keymap_custom_target<'a>(
    registry: &KeymapRegistry,
    active_name: &str,
    explicit: Option<&'a str>,
) -> Result<String, KeymapTargetError<'a>> {
    explicit.map_or_else(
        || {
            registry
                .find(active_name)
                .filter(|entry| entry.is_custom)
                .map(|entry| entry.name.clone())
                .ok_or(KeymapTargetError::BuiltInActive)
        },
        |raw| {
            if KeymapPreset::parse_name(raw).is_some() {
                return Err(KeymapTargetError::BuiltInExplicit(raw));
            }
            normalize_custom_keymap_name(raw).ok_or(KeymapTargetError::InvalidName(raw))
        },
    )
}
