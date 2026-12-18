//! Custom keymap `.toml` file lifecycle (`new` / `edit`) and banner summary formatting.

use std::{
    io,
    path::{Path, PathBuf},
};

use super::{
    KeymapFile, KeymapPreset, KeymapRegistry,
    file::normalize_custom_keymap_name,
    scaffold::{KeymapScaffoldSection, render_keymap_scaffold},
};
use crate::{
    BannerKind,
    custom_file::{resolve_existing_toml_file, validated_custom_name, write_new_toml_file},
    open_file_in_os, shorten_path_display,
};

/// Outcome of creating, opening, or updating a custom keymap `.toml` file on disk.
#[derive(Debug, Clone, PartialEq)]
pub enum KeymapFileOutcome {
    /// Created a new custom `.toml` keymap file, reloaded the registry, and opened it in the OS editor.
    Created {
        /// Canonical lowercase name of the newly created custom keymap.
        name: String,
        /// Path to the created `.toml` file on disk.
        path: PathBuf,
        /// Reloaded registry containing the newly created keymap.
        registry: KeymapRegistry,
    },
    /// Opened an existing `.toml` file in the OS editor.
    Opened(PathBuf),
    /// Non-destructively appended newly available actions and/or sections to an existing keymap file.
    Updated {
        /// Canonical lowercase name of the updated custom keymap.
        name: String,
        /// Path to the updated `.toml` file on disk.
        path: PathBuf,
        /// Newly added action identifiers (e.g. `"chat.sidebar.mark_read"`).
        added_actions: Vec<String>,
        /// Newly added section headers (e.g. `"[chat.modals]"`).
        added_sections: Vec<String>,
    },
    /// `/keymap update` found no missing sections or actions.
    AlreadyUpToDate(String),
    /// `/keymap new <name>` refused because `<name>.toml` already exists.
    AlreadyExists(String),
    /// `/keymap edit <name>` or `/keymap update <name>` refused because `<name>.toml` does not exist.
    NotFound(String),
    /// `/keymap update` refused to modify a file containing malformed TOML.
    InvalidToml {
        /// Canonical lowercase name of the malformed custom keymap.
        name: String,
        /// TOML parse error detail.
        detail: String,
    },
    /// Filesystem or OS-launcher failure.
    Failed(String),
}

/// Locale-agnostic banner parts derived from [`KeymapFileOutcome`] for app i18n formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapBanner {
    /// Banner severity (`Info` or `Error`).
    pub kind: BannerKind,
    /// Locale key suffix under `cmd.keymap_<suffix>` / `keymap.<suffix>`.
    pub suffix: &'static str,
    /// Primary parameter (`name`, shortened `path`, or error `detail`).
    pub value: String,
    /// Secondary detail (concise action list, section names, or TOML parse error).
    pub detail: String,
    /// Number of added actions (used by `"updated_summary"`).
    pub count: usize,
}

impl KeymapFileOutcome {
    /// Converts this outcome into a [`KeymapBanner`] for localized app banner rendering.
    ///
    /// `suffix` is one of `"created"`, `"opened"`, `"updated_list"`, `"updated_summary"`,
    /// `"up_to_date"`, `"already_exists"`, `"not_found"`, `"invalid_toml"`, or `"open_failed"`.
    #[must_use]
    pub fn into_banner(self) -> KeymapBanner {
        match self {
            Self::Created { path, .. } => KeymapBanner::simple(
                BannerKind::Info,
                "created",
                shorten_path_display(&path.display().to_string(), 48),
            ),
            Self::Opened(path) => KeymapBanner::simple(
                BannerKind::Info,
                "opened",
                shorten_path_display(&path.display().to_string(), 48),
            ),
            Self::Updated {
                name,
                added_actions,
                added_sections,
                ..
            } => format_updated_banner(name, &added_actions, &added_sections),
            Self::AlreadyUpToDate(name) => {
                KeymapBanner::simple(BannerKind::Info, "up_to_date", name)
            }
            Self::AlreadyExists(name) => {
                KeymapBanner::simple(BannerKind::Error, "already_exists", name)
            }
            Self::NotFound(name) => KeymapBanner::simple(BannerKind::Error, "not_found", name),
            Self::InvalidToml { name, detail } => KeymapBanner {
                kind: BannerKind::Error,
                suffix: "invalid_toml",
                value: name,
                detail,
                count: 0,
            },
            Self::Failed(detail) => KeymapBanner::simple(BannerKind::Error, "open_failed", detail),
        }
    }
}

impl KeymapBanner {
    const fn simple(kind: BannerKind, suffix: &'static str, value: String) -> Self {
        Self {
            kind,
            suffix,
            value,
            detail: String::new(),
            count: 0,
        }
    }
}

fn format_updated_banner(
    name: String,
    added_actions: &[String],
    added_sections: &[String],
) -> KeymapBanner {
    if added_actions.len() <= 4 {
        return KeymapBanner {
            kind: BannerKind::Info,
            suffix: "updated_list",
            value: name,
            detail: added_actions.join(", "),
            count: added_actions.len(),
        };
    }
    let mut unique_sections: Vec<String> = Vec::new();
    for action in added_actions {
        if let Some((sec, _)) = action.rsplit_once('.') {
            let tag = format!("[{sec}]");
            if !unique_sections.contains(&tag) {
                unique_sections.push(tag);
            }
        }
    }
    for sec in added_sections {
        if !unique_sections.contains(sec) {
            unique_sections.push(sec.clone());
        }
    }
    KeymapBanner {
        kind: BannerKind::Info,
        suffix: "updated_summary",
        value: name,
        detail: unique_sections.join(", "),
        count: added_actions.len(),
    }
}

/// Applies a [`KeymapFileOutcome`], invoking `on_created` with `(name, reloaded_registry)` when a
/// new keymap file was created, and returning the localized [`KeymapBanner`] descriptor.
#[must_use]
pub fn apply_keymap_file_outcome(
    mut outcome: KeymapFileOutcome,
    on_created: impl FnOnce(String, KeymapRegistry),
) -> KeymapBanner {
    if let KeymapFileOutcome::Created { name, registry, .. } = &mut outcome {
        on_created(name.clone(), std::mem::take(registry));
    }
    outcome.into_banner()
}

/// Creates a brand-new `<dir>/<name>.toml` custom keymap file using `create_new(true)`.
///
/// # Errors
///
/// Returns [`io::Error`] with:
/// - [`io::ErrorKind::InvalidInput`] if `raw_name` is invalid or reserved,
/// - [`io::ErrorKind::AlreadyExists`] if `<dir>/<name>.toml` already exists,
/// - any underlying I/O error if creating directories or writing fails.
pub fn create_keymap_file(
    dir: &Path,
    raw_name: &str,
    base: KeymapPreset,
    source_overrides: Option<&KeymapFile>,
    app_sections: &[KeymapScaffoldSection],
) -> io::Result<PathBuf> {
    let name = validated_custom_name(raw_name, "keymap", normalize_custom_keymap_name)?;
    let content = render_keymap_scaffold(&name, base, source_overrides, app_sections);
    write_new_toml_file(dir, &name, &content)
}

/// Creates a new custom keymap file, reloads [`KeymapRegistry`], and opens it in the OS editor.
#[must_use]
pub fn create_and_open_keymap_file(
    dir: &Path,
    raw_name: &str,
    base: KeymapPreset,
    source_overrides: Option<&KeymapFile>,
    app_sections: &[KeymapScaffoldSection],
) -> KeymapFileOutcome {
    match create_keymap_file(dir, raw_name, base, source_overrides, app_sections) {
        Ok(path) => match open_file_in_os(&path) {
            Ok(()) => {
                let name =
                    normalize_custom_keymap_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
                let registry = KeymapRegistry::load_from_dir(dir);
                KeymapFileOutcome::Created {
                    name,
                    path,
                    registry,
                }
            }
            Err(err) => KeymapFileOutcome::Failed(err.to_string()),
        },
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let name =
                normalize_custom_keymap_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
            KeymapFileOutcome::AlreadyExists(name)
        }
        Err(err) => KeymapFileOutcome::Failed(err.to_string()),
    }
}

/// Opens an existing custom keymap `.toml` file in the OS default editor.
#[must_use]
pub fn open_existing_keymap_file(dir: &Path, raw_name: &str) -> KeymapFileOutcome {
    let name = match validated_custom_name(raw_name, "keymap", normalize_custom_keymap_name) {
        Ok(name) => name,
        Err(err) => return KeymapFileOutcome::Failed(err.to_string()),
    };
    match resolve_existing_toml_file(dir, &name, "keymap") {
        Ok(path) => match open_file_in_os(&path) {
            Ok(()) => KeymapFileOutcome::Opened(path),
            Err(err) => KeymapFileOutcome::Failed(err.to_string()),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => KeymapFileOutcome::NotFound(name),
        Err(err) => KeymapFileOutcome::Failed(err.to_string()),
    }
}
