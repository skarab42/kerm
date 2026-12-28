//! Custom theme name validation, `/theme` argument parsing, and `.toml` file scaffolding.

use std::{
    io,
    path::{Path, PathBuf},
};

use super::{
    AUTO_THEME_NAME, PaletteRegistry, ThemeColor, ThemePalette, ThemePreset,
    color::format_color_toml,
};
use crate::{
    custom_file::{
        RawCustomCommandArg, SubcommandMatch, match_subcommand, normalize_custom_name,
        parse_custom_command_arg, resolve_existing_toml_file, validated_custom_name,
        write_new_toml_file,
    },
    os::open_file_in_os,
};

/// Reserved subcommand names that custom `.toml` themes cannot shadow.
const RESERVED_THEME_SUBCOMMANDS: &[&str] = &["new", "edit", "reload", AUTO_THEME_NAME];

/// Parsed sub-argument of `/theme auto [on|off]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoThemeArg<'a> {
    /// Bare `/theme auto`: toggle automatic light/dark theme switching.
    Toggle,
    /// `/theme auto on`: enable automatic light/dark theme switching.
    On,
    /// `/theme auto off`: disable automatic light/dark theme switching.
    Off,
    /// `/theme auto <invalid>`: unrecognized argument tail.
    Invalid(&'a str),
}

impl<'a> AutoThemeArg<'a> {
    /// Resolves this argument against the current `theme_auto` flag, returning the target value or
    /// the unrecognized raw argument.
    ///
    /// # Errors
    ///
    /// Returns `Err(raw)` when `self` is [`Self::Invalid`].
    pub const fn resolve(self, current: bool) -> Result<bool, &'a str> {
        match self {
            Self::Toggle => Ok(!current),
            Self::On => Ok(true),
            Self::Off => Ok(false),
            Self::Invalid(raw) => Err(raw),
        }
    }
}

/// Parsed intent of a `/theme [arg]` slash-command argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeCommandArg<'a> {
    /// No argument: open the interactive theme picker.
    Picker,
    /// `reload`: reload custom `.toml` themes from disk.
    Reload,
    /// `new [name]`: scaffold a new custom theme `.toml` file (`None` when `<name>` was omitted).
    New(Option<&'a str>),
    /// `edit [name]`: open an existing custom theme `.toml` file (`None` targets the active custom theme).
    Edit(Option<&'a str>),
    /// `auto [on|off]`: toggle or explicitly set automatic light/dark theme switching.
    Auto(AutoThemeArg<'a>),
    /// `<name>`: switch to a built-in or custom theme by name.
    Select(&'a str),
}

/// Outcome of creating or opening a custom theme `.toml` file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeFileOutcome {
    /// Created a new custom `.toml` theme file, reloaded the registry, and opened it in the OS editor.
    Created {
        /// Canonical lowercase name of the newly created custom theme.
        name: String,
        /// Path to the created `.toml` file on disk.
        path: PathBuf,
        /// Reloaded registry containing the newly created theme.
        registry: PaletteRegistry,
    },
    /// Opened an existing `.toml` file in the OS editor.
    Opened(PathBuf),
    /// `/theme new <name>` refused because `<name>.toml` already exists.
    AlreadyExists(String),
    /// `/theme edit <name>` refused because `<name>.toml` does not exist.
    NotFound(String),
    /// Filesystem or OS-launcher failure.
    Failed(String),
}

/// Error returned when resolving the target theme for `/theme edit [name]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeEditTargetError<'a> {
    /// Bare `/theme edit` was invoked while a built-in preset is active.
    BuiltInActive,
    /// Explicit `[name]` is invalid or reserved.
    InvalidName(&'a str),
}

/// Resolves the canonical custom theme name for `/theme edit [explicit]`.
///
/// # Errors
///
/// Returns [`ThemeEditTargetError::BuiltInActive`] when `explicit` is `None` and `active_name` is
/// not a custom theme, or [`ThemeEditTargetError::InvalidName`] when `explicit` is invalid or
/// reserved.
pub fn resolve_theme_edit_target<'a>(
    registry: &PaletteRegistry,
    active_name: &str,
    explicit: Option<&'a str>,
) -> Result<String, ThemeEditTargetError<'a>> {
    explicit.map_or_else(
        || {
            if registry.find(active_name).is_some_and(|e| e.is_custom) {
                Ok(active_name.to_owned())
            } else {
                Err(ThemeEditTargetError::BuiltInActive)
            }
        },
        |raw| normalize_custom_theme_name(raw).ok_or(ThemeEditTargetError::InvalidName(raw)),
    )
}

/// Parses the trimmed argument tail of a `/theme` slash command.
#[must_use]
pub fn parse_theme_command_arg(raw: &str) -> ThemeCommandArg<'_> {
    let trimmed = raw.trim();
    match match_subcommand(trimmed, AUTO_THEME_NAME) {
        SubcommandMatch::Bare => return ThemeCommandArg::Auto(AutoThemeArg::Toggle),
        SubcommandMatch::Arg(arg) if arg.eq_ignore_ascii_case("on") => {
            return ThemeCommandArg::Auto(AutoThemeArg::On);
        }
        SubcommandMatch::Arg(arg) if arg.eq_ignore_ascii_case("off") => {
            return ThemeCommandArg::Auto(AutoThemeArg::Off);
        }
        SubcommandMatch::Arg(arg) => return ThemeCommandArg::Auto(AutoThemeArg::Invalid(arg)),
        SubcommandMatch::NoMatch => {}
    }
    match parse_custom_command_arg(trimmed, false) {
        RawCustomCommandArg::Picker => ThemeCommandArg::Picker,
        RawCustomCommandArg::Reload => ThemeCommandArg::Reload,
        RawCustomCommandArg::New(arg) => ThemeCommandArg::New(arg),
        RawCustomCommandArg::Edit(arg) => ThemeCommandArg::Edit(arg),
        RawCustomCommandArg::Update(_) | RawCustomCommandArg::Select(_) => {
            ThemeCommandArg::Select(trimmed)
        }
    }
}

/// Validates and normalizes a custom theme file stem to lowercase.
///
/// Rejects empty names, leading dots, path traversal, forbidden filename characters,
/// whitespace/control characters, non-single-component paths, and reserved built-in/subcommand
/// names.
#[must_use]
pub fn normalize_custom_theme_name(raw: &str) -> Option<String> {
    normalize_custom_name(raw, RESERVED_THEME_SUBCOMMANDS, |lower| {
        ThemePreset::parse_name(lower).is_some()
    })
}

fn validated_theme_name(raw_name: &str) -> io::Result<String> {
    validated_custom_name(raw_name, "theme", normalize_custom_theme_name)
}

/// Creates a brand-new self-contained `<dir>/<name>.toml` file cloned from `source`.
///
/// Creates `dir` if needed and uses `create_new(true)` so an existing file is never overwritten.
/// Preserves `is_light`, `surface_bg`, and `surface_fg` alongside all semantic tokens.
///
/// # Errors
///
/// Returns [`io::Error`] with:
/// - [`io::ErrorKind::InvalidInput`] if `raw_name` is invalid or reserved,
/// - [`io::ErrorKind::AlreadyExists`] if `<dir>/<name>.toml` already exists,
/// - any underlying I/O error if creating directories or writing the file fails.
pub fn create_theme_file(dir: &Path, raw_name: &str, source: ThemePalette) -> io::Result<PathBuf> {
    let name = validated_theme_name(raw_name)?;
    let content = starter_theme_template(&name, source);
    write_new_toml_file(dir, &name, &content)
}

/// Resolves an existing `<dir>/<name>.toml` custom theme file without creating it.
///
/// # Errors
///
/// Returns [`io::Error`] with:
/// - [`io::ErrorKind::InvalidInput`] if `raw_name` is invalid or reserved,
/// - [`io::ErrorKind::NotFound`] if `<dir>/<name>.toml` does not exist as a file.
pub fn resolve_existing_theme_file(dir: &Path, raw_name: &str) -> io::Result<PathBuf> {
    let name = validated_theme_name(raw_name)?;
    resolve_existing_toml_file(dir, &name, "theme")
}

/// Creates a new custom theme file cloned from `source`, reloads the registry, and opens it in the OS editor.
#[must_use]
pub fn create_and_open_theme_file(
    dir: &Path,
    raw_name: &str,
    source: ThemePalette,
) -> ThemeFileOutcome {
    match create_theme_file(dir, raw_name, source) {
        Ok(path) => match open_file_in_os(&path) {
            Ok(()) => {
                let name =
                    normalize_custom_theme_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
                let registry = PaletteRegistry::load_from_dir(dir);
                ThemeFileOutcome::Created {
                    name,
                    path,
                    registry,
                }
            }
            Err(err) => ThemeFileOutcome::Failed(err.to_string()),
        },
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let name = normalize_custom_theme_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
            ThemeFileOutcome::AlreadyExists(name)
        }
        Err(err) => ThemeFileOutcome::Failed(err.to_string()),
    }
}

/// Opens an existing custom theme `.toml` file in the OS default editor.
#[must_use]
pub fn open_existing_theme_file(dir: &Path, raw_name: &str) -> ThemeFileOutcome {
    match resolve_existing_theme_file(dir, raw_name) {
        Ok(path) => match open_file_in_os(&path) {
            Ok(()) => ThemeFileOutcome::Opened(path),
            Err(err) => ThemeFileOutcome::Failed(err.to_string()),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let name = normalize_custom_theme_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
            ThemeFileOutcome::NotFound(name)
        }
        Err(err) => ThemeFileOutcome::Failed(err.to_string()),
    }
}

fn palette_toml_tokens(source: ThemePalette) -> [(&'static str, ThemeColor); 23] {
    [
        ("surface_bg", source.surface_bg),
        ("surface_fg", source.surface_fg),
        (
            "surface_base",
            source.surface_base.unwrap_or(ThemeColor::Reset),
        ),
        (
            "surface_panel",
            source.surface_panel.unwrap_or(ThemeColor::Reset),
        ),
        (
            "surface_input",
            source.surface_input.unwrap_or(ThemeColor::Reset),
        ),
        (
            "surface_elevated",
            source.surface_elevated.unwrap_or(ThemeColor::Reset),
        ),
        ("accent", source.accent),
        ("accent_secondary", source.accent_secondary),
        ("badge_fg", source.badge_fg),
        ("border_active", source.border_active),
        ("border_inactive", source.border_inactive),
        ("divider", source.divider),
        ("text", source.text),
        ("text_muted", source.text_muted),
        ("selection_bg", source.selection_bg),
        ("selection_fg", source.selection_fg),
        ("badge_unread", source.badge_unread),
        ("badge_mention", source.badge_mention),
        ("status_online", source.status_online),
        ("status_away", source.status_away),
        ("status_dnd", source.status_dnd),
        ("status_offline", source.status_offline),
        ("error", source.error),
    ]
}

fn starter_theme_template(name: &str, source: ThemePalette) -> String {
    let mut out = format!(
        "# kerm custom theme: {name}\n\
         # Edit any color below, save, and run `/theme reload` inside kerm.\n\
         # Formats: \"#RRGGBB\", \"#RRGGBBAA\" (alpha ignored), \"#RGB\", named ANSI, \"0\"..\"255\", \"reset\".\n\n\
         is_light = {}\n",
        source.is_light
    );
    for (key, color) in palette_toml_tokens(source) {
        out.push_str(key);
        out.push_str(" = \"");
        out.push_str(&format_color_toml(color));
        out.push_str("\"\n");
    }
    let palette = source
        .nick_palette
        .iter()
        .map(|&color| format!("\"{}\"", format_color_toml(color)))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str("nick_palette = [");
    out.push_str(&palette);
    out.push_str("]\n");
    out
}
