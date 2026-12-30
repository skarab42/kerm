//! Shared custom `.toml` file naming, subcommand parsing, and directory scanning helpers
//! reused by custom themes (`themes/<name>.toml`) and custom keymaps (`keymaps/<name>.toml`).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Component, Path, PathBuf},
};

use tracing::warn;

/// Path separators and Windows-illegal filename characters (including `:` for drive prefixes / NTFS ADS).
const FORBIDDEN_NAME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// Result of matching a leading slash-command subcommand keyword (e.g. `new`, `edit`, `update`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubcommandMatch<'a> {
    /// Input does not begin with the subcommand keyword.
    NoMatch,
    /// Input matches the keyword with no trailing argument.
    Bare,
    /// Input matches the keyword followed by a trimmed non-empty argument.
    Arg(&'a str),
}

/// Matches a case-insensitive leading keyword `kw` in `trimmed`, returning whether it appeared
/// bare or followed by whitespace and a non-empty argument tail.
#[must_use]
pub fn match_subcommand<'a>(trimmed: &'a str, kw: &str) -> SubcommandMatch<'a> {
    if trimmed.eq_ignore_ascii_case(kw) {
        return SubcommandMatch::Bare;
    }
    let Some(prefix) = trimmed.get(..kw.len()) else {
        return SubcommandMatch::NoMatch;
    };
    let Some(rest) = trimmed.get(kw.len()..) else {
        return SubcommandMatch::NoMatch;
    };
    if prefix.eq_ignore_ascii_case(kw) && rest.starts_with(char::is_whitespace) {
        let arg = rest.trim();
        return if arg.is_empty() {
            SubcommandMatch::Bare
        } else {
            SubcommandMatch::Arg(arg)
        };
    }
    SubcommandMatch::NoMatch
}

/// Shared parsed intent for `/theme` and `/keymap` slash commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawCustomCommandArg<'a> {
    /// No argument: open the interactive picker.
    Picker,
    /// `reload`: reload custom `.toml` files from disk.
    Reload,
    /// `new [name]`: scaffold a new custom `.toml` file.
    New(Option<&'a str>),
    /// `edit [name]`: open an existing custom `.toml` file.
    Edit(Option<&'a str>),
    /// `update [name]`: non-destructively append new entries (when enabled).
    Update(Option<&'a str>),
    /// `<name>`: select a built-in or custom entry by name.
    Select(&'a str),
}

/// Parses a `/theme` or `/keymap` argument tail into a [`RawCustomCommandArg`].
#[must_use]
pub fn parse_custom_command_arg(raw: &str, allow_update: bool) -> RawCustomCommandArg<'_> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return RawCustomCommandArg::Picker;
    }
    if trimmed.eq_ignore_ascii_case("reload") {
        return RawCustomCommandArg::Reload;
    }
    match match_subcommand(trimmed, "new") {
        SubcommandMatch::Bare => return RawCustomCommandArg::New(None),
        SubcommandMatch::Arg(arg) => return RawCustomCommandArg::New(Some(arg)),
        SubcommandMatch::NoMatch => {}
    }
    match match_subcommand(trimmed, "edit") {
        SubcommandMatch::Bare => return RawCustomCommandArg::Edit(None),
        SubcommandMatch::Arg(arg) => return RawCustomCommandArg::Edit(Some(arg)),
        SubcommandMatch::NoMatch => {}
    }
    if allow_update {
        match match_subcommand(trimmed, "update") {
            SubcommandMatch::Bare => return RawCustomCommandArg::Update(None),
            SubcommandMatch::Arg(arg) => return RawCustomCommandArg::Update(Some(arg)),
            SubcommandMatch::NoMatch => {}
        }
    }
    RawCustomCommandArg::Select(trimmed)
}

/// Validates and normalizes a custom `.toml` file stem to lowercase.
///
/// Rejects empty names, leading dots, path traversal, forbidden filename characters,
/// whitespace/control characters, non-single-component paths, built-in preset names, and
/// reserved subcommand names.
#[must_use]
pub fn normalize_custom_name(
    raw: &str,
    reserved_subcommands: &[&str],
    is_builtin: impl Fn(&str) -> bool,
) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.starts_with('.')
        || lower.contains("..")
        || lower.contains(FORBIDDEN_NAME_CHARS)
        || lower
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || is_builtin(&lower)
        || reserved_subcommands.contains(&lower.as_str())
        || !is_single_normal_filename(&lower)
    {
        return None;
    }
    Some(lower)
}

fn is_single_normal_filename(stem: &str) -> bool {
    let filename = format!("{stem}.toml");
    let mut components = Path::new(&filename).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

/// Validates `raw_name` via `normalize`, returning `io::ErrorKind::InvalidInput` if rejected.
///
/// # Errors
///
/// Returns [`io::ErrorKind::InvalidInput`] if `normalize(raw_name)` returns `None`.
pub fn validated_custom_name(
    raw_name: &str,
    kind: &str,
    normalize: impl Fn(&str) -> Option<String>,
) -> io::Result<String> {
    normalize(raw_name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid or reserved custom {kind} name: {raw_name:?}"),
        )
    })
}

/// Creates a brand-new `<dir>/<name>.toml` file atomically (`create_new(true)`) with `content`.
///
/// # Errors
///
/// Returns [`io::Error`] if creating `dir` or writing `<dir>/<name>.toml` fails
/// (including [`io::ErrorKind::AlreadyExists`] when the file already exists).
pub fn write_new_toml_file(dir: &Path, name: &str, content: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{name}.toml"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    io::Write::write_all(&mut file, content.as_bytes())?;
    Ok(path)
}

/// Resolves an existing `<dir>/<name>.toml` file, returning `io::ErrorKind::NotFound` if absent.
///
/// # Errors
///
/// Returns [`io::ErrorKind::NotFound`] if `<dir>/<name>.toml` is not an existing regular file.
pub fn resolve_existing_toml_file(dir: &Path, name: &str, kind: &str) -> io::Result<PathBuf> {
    let path = dir.join(format!("{name}.toml"));
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("custom {kind} '{name}' not found"),
        ));
    }
    Ok(path)
}

/// Collects and sorts all `*.toml` regular file paths inside `dir`.
///
/// Returns an empty list if `dir` does not exist or cannot be read (logging a warning on non-`NotFound` errors).
#[must_use]
pub fn collect_sorted_toml_paths(dir: &Path, kind: &str) -> Vec<PathBuf> {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(dir),
                error = %err,
                kind,
                "failed to read custom directory; using built-ins"
            );
            return Vec::new();
        }
    };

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
                    filename = %kerm_core::log_filename(dir),
                    error = %err,
                    kind,
                    "failed to inspect entry in custom directory"
                );
            }
        }
    }
    paths.sort();
    paths
}

/// Common name accessor implemented by registry entries (`PaletteEntry`, `ThemeEntry`, `KeymapEntry`).
pub trait NamedEntry {
    /// Returns the canonical lowercase identifier for this entry.
    fn entry_name(&self) -> &str;
}

/// Finds an entry by case-insensitive, trimmed name.
#[must_use]
pub fn find_named<'a, E: NamedEntry>(entries: &'a [E], name: &str) -> Option<&'a E> {
    let needle = name.trim();
    entries
        .iter()
        .find(|entry| entry.entry_name().eq_ignore_ascii_case(needle))
}

/// Collects all entry names in order for completion.
#[must_use]
pub fn entry_names<E: NamedEntry>(entries: &[E]) -> Vec<&str> {
    entries.iter().map(NamedEntry::entry_name).collect()
}

/// Joins all entry names with `", "`.
#[must_use]
pub fn join_entry_names<E: NamedEntry>(entries: &[E]) -> String {
    entry_names(entries).join(", ")
}

/// Canonicalizes a CLI `--theme` / `--keymap` override against `entries`, or warns and clears it.
pub fn validate_cli_named<E: NamedEntry>(
    entries: &[E],
    cli_value: &mut Option<String>,
    flag: &str,
) {
    if let Some(raw) = cli_value.as_deref() {
        if let Some(entry) = find_named(entries, raw) {
            *cli_value = Some(entry.entry_name().to_owned());
        } else {
            warn!(
                flag,
                value = raw,
                available = %join_entry_names(entries),
                "unknown CLI value; ignoring override"
            );
            *cli_value = None;
        }
    }
}

/// Validates a `.toml` file's stem against `normalize` and `existing`, then reads its UTF-8 text.
///
/// Logs a warning and returns `None` on non-UTF-8 stem, invalid/reserved name, duplicate name, or read error.
pub fn read_custom_toml_entry<V>(
    path: &Path,
    existing: &BTreeMap<String, V>,
    normalize: impl Fn(&str) -> Option<String>,
    kind: &str,
) -> Option<(String, String)> {
    let Some(raw_stem) = path.file_stem().and_then(|s| s.to_str()) else {
        warn!(
            filename = %kerm_core::log_filename(path),
            kind,
            "skipping custom entry with non-UTF-8 filename"
        );
        return None;
    };
    let Some(name) = normalize(raw_stem) else {
        warn!(
            filename = %kerm_core::log_filename(path),
            stem = raw_stem,
            kind,
            "skipping custom entry with reserved or invalid name"
        );
        return None;
    };
    if existing.contains_key(&name) {
        warn!(
            filename = %kerm_core::log_filename(path),
            name = name.as_str(),
            kind,
            "skipping duplicate custom entry name"
        );
        return None;
    }
    match fs::read_to_string(path) {
        Ok(raw) => Some((name, raw)),
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                error = %err,
                kind,
                "failed to read custom entry; skipping"
            );
            None
        }
    }
}
