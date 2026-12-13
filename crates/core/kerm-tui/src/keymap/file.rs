//! Loading, starter-template generation, and OS opening for `<config_dir>/kerm/keymap.toml`.

use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    process::{Command, Stdio},
};

use serde::Deserialize;
use tracing::warn;

use super::{CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction};

/// Concise starter template written by [`ensure_keymap_file`] when `keymap.toml` does not exist.
const STARTER_KEYMAP_TEMPLATE: &str = "\
# kerm keybinding overrides
#
# Syntax: single string (\"Ctrl+K\") or array ([\"Up\", \"k\"]).
# Use an empty list ([]) to unbind an action.
# Multi-key sequences are space-separated (\"g g\").
#
# [common.global]
# quit = [\"Ctrl+C\", \"Ctrl+Q\"]
#
# [common.nav]
# jump_top = [\"g g\", \"Home\"]
# jump_bottom = [\"G\", \"End\"]
#
# [common.composer]
# newline = [\"Shift+Enter\", \"Alt+Enter\", \"Ctrl+J\"]
";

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

/// Parsed user keybinding override file (`<config_dir>/kerm/keymap.toml`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeymapFile {
    table: toml::Table,
}

impl KeymapFile {
    /// Loads `keymap.toml` from `path`, returning an empty file if missing or malformed.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to read keymap.toml; using preset defaults"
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
                warn!(error = %err, "malformed keymap.toml; using preset defaults");
                Self::default()
            }
        }
    }

    /// Returns `true` if no override tables are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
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
                        "ignoring invalid keymap.toml entry"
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
                    "ignoring unknown action in keymap.toml"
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

/// Ensures `keymap.toml` exists at `path`, creating parent directories and writing a starter
/// template when absent.
///
/// Returns `Ok(true)` if the file was created, or `Ok(false)` if it already existed.
///
/// # Errors
///
/// Returns [`io::Error`] if creating parent directories or writing the template fails.
pub fn ensure_keymap_file(path: &Path) -> io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            io::Write::write_all(&mut file, STARTER_KEYMAP_TEMPLATE.as_bytes())?;
            Ok(true)
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

/// Opens a local file `path` in the OS default application without shell parsing.
///
/// # Errors
///
/// Returns [`io::Error`] if the path is not valid UTF-8, contains control characters, or the OS
/// launcher fails to spawn.
pub fn open_file_in_os(path: &Path) -> io::Result<()> {
    let target = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path is not valid UTF-8"))?;
    open_target_in_os(target)
}

/// Launches a local file path or `http(s)://` URL in the OS default application without shell
/// parsing.
///
/// # Errors
///
/// Returns [`io::Error`] if `target` is empty, contains control characters, or spawning fails.
pub fn open_target_in_os(target: &str) -> io::Result<()> {
    if target.trim().is_empty() || target.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid OS open target",
        ));
    }
    spawn_os_open(target)
}

#[cfg(target_os = "windows")]
fn spawn_os_open(target: &str) -> io::Result<()> {
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Process -FilePath $env:KERM_OPEN_TARGET",
        ])
        .env("KERM_OPEN_TARGET", target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(not(target_os = "windows"))]
fn spawn_os_open(target: &str) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    Command::new(program)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
