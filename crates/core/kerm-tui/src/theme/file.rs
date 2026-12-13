//! Custom theme name validation, `/theme` argument parsing, and `.toml` file management.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use super::{Theme, ThemePreset, ThemeRegistry, parser::format_color_toml};
use crate::{BannerKind, open_file_in_os};

/// Reserved subcommand names that custom `.toml` themes cannot shadow.
const RESERVED_THEME_SUBCOMMANDS: &[&str] = &["new", "edit", "reload"];

/// Path separators and Windows-illegal filename characters (including `:` for drive prefixes / NTFS ADS).
const FORBIDDEN_THEME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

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
        registry: ThemeRegistry,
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

impl ThemeFileOutcome {
    /// Converts this outcome into `(BannerKind, locale_key_suffix, value)` for UI banners.
    ///
    /// `locale_key_suffix` is one of `"created"`, `"opened"`, `"already_exists"`, `"not_found"`,
    /// or `"open_failed"`. Paths are shortened for 80-column banner display.
    #[must_use]
    pub fn into_banner_parts(self) -> (BannerKind, &'static str, String) {
        match self {
            Self::Created { path, .. } => (
                BannerKind::Info,
                "created",
                crate::shorten_path_display(&path.display().to_string(), 48),
            ),
            Self::Opened(path) => (
                BannerKind::Info,
                "opened",
                crate::shorten_path_display(&path.display().to_string(), 48),
            ),
            Self::AlreadyExists(name) => (BannerKind::Error, "already_exists", name),
            Self::NotFound(name) => (BannerKind::Error, "not_found", name),
            Self::Failed(detail) => (BannerKind::Error, "open_failed", detail),
        }
    }
}

/// Resolves the canonical custom theme name for `/theme edit [explicit]`.
///
/// # Errors
///
/// Returns [`ThemeEditTargetError::BuiltInActive`] when `explicit` is `None` and `active_name` is
/// not a custom theme, or [`ThemeEditTargetError::InvalidName`] when `explicit` is invalid or
/// reserved.
pub fn resolve_theme_edit_target<'a>(
    registry: &ThemeRegistry,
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
    if trimmed.is_empty() {
        return ThemeCommandArg::Picker;
    }
    if trimmed.eq_ignore_ascii_case("reload") {
        return ThemeCommandArg::Reload;
    }
    match match_subcommand(trimmed, "new") {
        SubcommandMatch::Bare => return ThemeCommandArg::New(None),
        SubcommandMatch::Arg(arg) => return ThemeCommandArg::New(Some(arg)),
        SubcommandMatch::NoMatch => {}
    }
    match match_subcommand(trimmed, "edit") {
        SubcommandMatch::Bare => return ThemeCommandArg::Edit(None),
        SubcommandMatch::Arg(arg) => return ThemeCommandArg::Edit(Some(arg)),
        SubcommandMatch::NoMatch => {}
    }
    ThemeCommandArg::Select(trimmed)
}

enum SubcommandMatch<'a> {
    NoMatch,
    Bare,
    Arg(&'a str),
}

fn match_subcommand<'a>(trimmed: &'a str, kw: &str) -> SubcommandMatch<'a> {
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

/// Validates and normalizes a custom theme file stem to lowercase.
///
/// Rejects empty names, leading dots, path traversal, forbidden filename characters,
/// whitespace/control characters, non-single-component paths, and reserved built-in/subcommand
/// names.
#[must_use]
pub fn normalize_custom_theme_name(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.starts_with('.')
        || lower.contains("..")
        || lower.contains(FORBIDDEN_THEME_CHARS)
        || lower
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || ThemePreset::parse_name(&lower).is_some()
        || RESERVED_THEME_SUBCOMMANDS.contains(&lower.as_str())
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

fn validated_theme_name(raw_name: &str) -> io::Result<String> {
    normalize_custom_theme_name(raw_name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid or reserved custom theme name: {raw_name:?}"),
        )
    })
}

/// Creates a brand-new self-contained `<dir>/<name>.toml` file cloned from `source`.
///
/// Creates `dir` if needed and uses `create_new(true)` so an existing file is never overwritten.
///
/// # Errors
///
/// Returns [`io::Error`] with:
/// - [`io::ErrorKind::InvalidInput`] if `raw_name` is invalid or reserved,
/// - [`io::ErrorKind::AlreadyExists`] if `<dir>/<name>.toml` already exists,
/// - any underlying I/O error if creating directories or writing the file fails.
pub fn create_theme_file(dir: &Path, raw_name: &str, source: Theme) -> io::Result<PathBuf> {
    let name = validated_theme_name(raw_name)?;
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{name}.toml"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let content = starter_theme_template(&name, source);
    io::Write::write_all(&mut file, content.as_bytes())?;
    Ok(path)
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
    let path = dir.join(format!("{name}.toml"));
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("custom theme '{name}' not found"),
        ));
    }
    Ok(path)
}

/// Creates a new custom theme file cloned from `source`, reloads the registry, and opens it in the OS editor.
#[must_use]
pub fn create_and_open_theme_file(dir: &Path, raw_name: &str, source: Theme) -> ThemeFileOutcome {
    match create_theme_file(dir, raw_name, source) {
        Ok(path) => match open_file_in_os(&path) {
            Ok(()) => {
                let name =
                    normalize_custom_theme_name(raw_name).unwrap_or_else(|| raw_name.to_owned());
                let registry = ThemeRegistry::load_from_dir(dir);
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

fn starter_theme_template(name: &str, source: Theme) -> String {
    let mut out = format!(
        "# kerm custom theme: {name}\n\
         # Edit any color below, save, and run `/theme reload` inside kerm.\n\
         # Formats: \"#RRGGBB\", \"#RRGGBBAA\" (alpha ignored), \"#RGB\", named ANSI, \"0\"..\"255\", \"reset\".\n\n"
    );
    let tokens = [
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
    ];
    for (key, color) in tokens {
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
