//! Custom `.toml` user theme registry and starter-file generation.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Component, Path, PathBuf},
};

use tracing::warn;

use super::{Theme, ThemePreset, parser::load_custom_theme_file};

/// Reserved subcommand names that custom `.toml` themes cannot shadow.
const RESERVED_THEME_SUBCOMMANDS: &[&str] = &["edit", "reload"];

/// Path separators and Windows-illegal filename characters (including `:` for drive prefixes / NTFS ADS).
const FORBIDDEN_THEME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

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

    /// Returns the target custom theme name for a bare `/theme edit`: the active theme when it is
    /// already custom, or `"custom"` when a built-in preset is active.
    #[must_use]
    pub fn default_edit_name(&self, active_name: &str) -> String {
        self.find(active_name)
            .filter(|entry| entry.is_custom)
            .map_or_else(|| "custom".to_owned(), |entry| entry.name.clone())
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

/// Parsed intent of a `/theme [arg]` slash-command argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeCommandArg<'a> {
    /// No argument: open the interactive theme picker.
    Picker,
    /// `reload`: reload custom `.toml` themes from disk.
    Reload,
    /// `edit [name]`: open (creating if needed) a custom theme `.toml` file.
    Edit(Option<&'a str>),
    /// `<name>`: switch to a built-in or custom theme by name.
    Select(&'a str),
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
    if trimmed.eq_ignore_ascii_case("edit") {
        return ThemeCommandArg::Edit(None);
    }
    if let Some(prefix) = trimmed.get(..4)
        && prefix.eq_ignore_ascii_case("edit")
        && let Some(rest) = trimmed.get(4..)
        && rest.starts_with(char::is_whitespace)
    {
        return ThemeCommandArg::Edit(Some(rest.trim()));
    }
    ThemeCommandArg::Select(trimmed)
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

/// Ensures `<dir>/<name>.toml` exists, creating `dir` and writing a commented starter template
/// inheriting from `base` when absent.
///
/// Returns `Ok((path, true))` if created, or `Ok((path, false))` if it already existed.
///
/// # Errors
///
/// Returns [`io::Error`] with [`io::ErrorKind::InvalidInput`] if `raw_name` is invalid or reserved,
/// or an I/O error if creating directories or writing the file fails.
pub fn ensure_theme_file(
    dir: &Path,
    raw_name: &str,
    base: ThemePreset,
) -> io::Result<(PathBuf, bool)> {
    let name = normalize_custom_theme_name(raw_name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid or reserved custom theme name: {raw_name:?}"),
        )
    })?;
    let path = dir.join(format!("{name}.toml"));
    if path.exists() {
        return Ok((path, false));
    }
    fs::create_dir_all(dir)?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            let content = starter_theme_template(&name, base);
            io::Write::write_all(&mut file, content.as_bytes())?;
            Ok((path, true))
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok((path, false)),
        Err(err) => Err(err),
    }
}

fn starter_theme_template(name: &str, base: ThemePreset) -> String {
    let base_name = base.as_str();
    format!(
        "# kerm custom theme: {name}\n\
         # Save and run `/theme reload` inside kerm to apply changes.\n\
         # Colors accept `#RRGGBB`, named ANSI colors (\"cyan\"), or 256-color indices (\"141\").\n\
         \n\
         base = \"{base_name}\"\n\
         \n\
         # accent = \"#b19cff\"\n\
         # accent_secondary = \"#66d9ef\"\n\
         # badge_fg = \"#181825\"\n\
         # border_active = \"#b19cff\"\n\
         # border_inactive = \"#4e5266\"\n\
         # divider = \"#3e4154\"\n\
         # text = \"reset\"\n\
         # text_muted = \"#8a8fa8\"\n\
         # selection_bg = \"#312f44\"\n\
         # selection_fg = \"#f5f5ff\"\n\
         # badge_unread = \"#74e0b3\"\n\
         # badge_mention = \"#ff79a8\"\n\
         # status_online = \"#74e0b3\"\n\
         # status_away = \"#f9d67a\"\n\
         # status_dnd = \"#ff79a8\"\n\
         # status_offline = \"#6c7086\"\n\
         # error = \"#ff7084\"\n\
         # nick_palette = [\"#ffb27a\", \"#66d9ef\", \"#74e0b3\", \"#f9d67a\", \"#ff9eb5\", \"#89b4fa\"]\n"
    )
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
