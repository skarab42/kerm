//! Ratatui semantic UI theme adapter over [`kerm_app::theme`] with `NO_COLOR` support.
//!
//! Widgets must consume [`Theme`] tokens rather than hardcoding terminal colors.

mod custom;
mod surface;
#[cfg(test)]
mod tests;

pub use kerm_app::theme::{
    AUTO_THEME_NAME, AutoThemeArg, ColorScheme, NamedColor, PaletteEntry, PaletteRegistry, Rgb,
    ThemeColor, ThemeCommandArg, ThemeEditTargetError, ThemeFileOutcome, ThemePalette, ThemePreset,
    create_and_open_theme_file, create_theme_file, nick_color_index, normalize_custom_theme_name,
    open_existing_theme_file, parse_theme_command_arg, resolve_existing_theme_file,
};
use ratatui::style::{Color, Modifier, Style};

pub(crate) use self::surface::paint_left_accent_column;
pub use self::{
    custom::{ThemeEntry, ThemeRegistry},
    surface::{clear_surface_rect, dim_backdrop, fill_surface, input_accent_bar},
};
use crate::BannerKind;

/// Semantic Ratatui color tokens adapted from [`ThemePalette`] for all `kerm` TUI widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// True when running in `NO_COLOR` monochrome mode.
    pub monochrome: bool,
    /// True when the palette is tuned for a light terminal background.
    pub is_light: bool,
    /// Optional tonal background for the main reading canvas (`None` inherits terminal default).
    pub surface_base: Option<Color>,
    /// Optional tonal background for secondary panels (sidebar, status strip).
    pub surface_panel: Option<Color>,
    /// Optional tonal background for interactive inputs (composers, form inputs, modal filters).
    pub surface_input: Option<Color>,
    /// Optional tonal background for floating overlays (modals, toasts).
    pub surface_elevated: Option<Color>,
    /// Primary UI accent color (focused indicators, brand pill).
    pub accent: Color,
    /// Secondary UI accent color (links, highlights, metadata).
    pub accent_secondary: Color,
    /// High-contrast foreground color used inside solid accent pills/badges.
    pub badge_fg: Color,
    /// Focused pane/card border color.
    pub border_active: Color,
    /// Unfocused pane/card border color.
    pub border_inactive: Color,
    /// Subtle structural divider color.
    pub divider: Color,
    /// Primary body text color (`ThemeColor::Reset` resolves to `surface_fg` when `surface_base`
    /// is `Some(_)`, and stays `Color::Reset` when `surface_base` is `None` or monochrome).
    pub text: Color,
    /// Muted secondary text color (timestamps, hints, inactive labels).
    pub text_muted: Color,
    /// Selected list item background color.
    pub selection_bg: Color,
    /// Selected list item foreground color.
    pub selection_fg: Color,
    /// Unread count badge color.
    pub badge_unread: Color,
    /// Mention / urgent badge color.
    pub badge_mention: Color,
    /// Online presence indicator color.
    pub status_online: Color,
    /// Away presence indicator color.
    pub status_away: Color,
    /// Do-not-disturb presence indicator color.
    pub status_dnd: Color,
    /// Offline presence indicator color.
    pub status_offline: Color,
    /// Error / destructive action highlight color.
    pub error: Color,
    /// Deterministic palette for distinguishing authors/participants.
    pub nick_palette: [Color; 6],
}

/// Converts a UI-agnostic [`ThemeColor`] into a Ratatui [`Color`].
#[must_use]
pub const fn to_ratatui_color(color: ThemeColor) -> Color {
    match color {
        ThemeColor::Reset => Color::Reset,
        ThemeColor::Rgb(Rgb { r, g, b }) => Color::Rgb(r, g, b),
        ThemeColor::Indexed(n) => Color::Indexed(n),
        ThemeColor::Named(named) => match named {
            NamedColor::Black => Color::Black,
            NamedColor::Red => Color::Red,
            NamedColor::Green => Color::Green,
            NamedColor::Yellow => Color::Yellow,
            NamedColor::Blue => Color::Blue,
            NamedColor::Magenta => Color::Magenta,
            NamedColor::Cyan => Color::Cyan,
            NamedColor::Gray => Color::Gray,
            NamedColor::DarkGray => Color::DarkGray,
            NamedColor::LightRed => Color::LightRed,
            NamedColor::LightGreen => Color::LightGreen,
            NamedColor::LightYellow => Color::LightYellow,
            NamedColor::LightBlue => Color::LightBlue,
            NamedColor::LightMagenta => Color::LightMagenta,
            NamedColor::LightCyan => Color::LightCyan,
            NamedColor::White => Color::White,
        },
    }
}

const fn to_surface_color(color: Option<ThemeColor>) -> Option<Color> {
    match color {
        Some(ThemeColor::Reset) | None => None,
        Some(c) => Some(to_ratatui_color(c)),
    }
}

impl From<ThemePalette> for Theme {
    fn from(palette: ThemePalette) -> Self {
        Self::from_palette(palette)
    }
}

impl Theme {
    /// Returns `true` when the `NO_COLOR` environment variable is set and non-empty
    /// (per <https://no-color.org/>).
    #[must_use]
    pub fn env_no_color() -> bool {
        std::env::var_os("NO_COLOR").is_some_and(|val| !val.is_empty())
    }

    /// Resolves a [`Theme`] for `preset`, returning [`Self::monochrome`] when `no_color` is active.
    #[must_use]
    pub const fn resolve(preset: ThemePreset, no_color: bool) -> Self {
        if no_color {
            Self::monochrome()
        } else {
            Self::from_preset(preset)
        }
    }

    /// Builds a [`Theme`] from a built-in [`ThemePreset`].
    #[must_use]
    pub const fn from_preset(preset: ThemePreset) -> Self {
        Self::from_palette(ThemePalette::from_preset(preset))
    }

    /// Adapts a UI-agnostic [`ThemePalette`] into a Ratatui [`Theme`].
    #[must_use]
    pub const fn from_palette(p: ThemePalette) -> Self {
        let surface_base = to_surface_color(p.surface_base);
        let text = match (surface_base, p.text) {
            (Some(_), ThemeColor::Reset) => to_ratatui_color(p.surface_fg),
            (_, other) => to_ratatui_color(other),
        };
        Self {
            monochrome: false,
            is_light: p.is_light,
            surface_base,
            surface_panel: to_surface_color(p.surface_panel),
            surface_input: to_surface_color(p.surface_input),
            surface_elevated: to_surface_color(p.surface_elevated),
            accent: to_ratatui_color(p.accent),
            accent_secondary: to_ratatui_color(p.accent_secondary),
            badge_fg: to_ratatui_color(p.badge_fg),
            border_active: to_ratatui_color(p.border_active),
            border_inactive: to_ratatui_color(p.border_inactive),
            divider: to_ratatui_color(p.divider),
            text,
            text_muted: to_ratatui_color(p.text_muted),
            selection_bg: to_ratatui_color(p.selection_bg),
            selection_fg: to_ratatui_color(p.selection_fg),
            badge_unread: to_ratatui_color(p.badge_unread),
            badge_mention: to_ratatui_color(p.badge_mention),
            status_online: to_ratatui_color(p.status_online),
            status_away: to_ratatui_color(p.status_away),
            status_dnd: to_ratatui_color(p.status_dnd),
            status_offline: to_ratatui_color(p.status_offline),
            error: to_ratatui_color(p.error),
            nick_palette: [
                to_ratatui_color(p.nick_palette[0]),
                to_ratatui_color(p.nick_palette[1]),
                to_ratatui_color(p.nick_palette[2]),
                to_ratatui_color(p.nick_palette[3]),
                to_ratatui_color(p.nick_palette[4]),
                to_ratatui_color(p.nick_palette[5]),
            ],
        }
    }

    /// Colorless theme adhering to `NO_COLOR` using terminal modifiers (`REVERSED`, `BOLD`, `DIM`).
    #[must_use]
    pub const fn monochrome() -> Self {
        Self {
            monochrome: true,
            is_light: false,
            surface_base: None,
            surface_panel: None,
            surface_input: None,
            surface_elevated: None,
            accent: Color::Reset,
            accent_secondary: Color::Reset,
            badge_fg: Color::Reset,
            border_active: Color::Reset,
            border_inactive: Color::Reset,
            divider: Color::Reset,
            text: Color::Reset,
            text_muted: Color::Reset,
            selection_bg: Color::Reset,
            selection_fg: Color::Reset,
            badge_unread: Color::Reset,
            badge_mention: Color::Reset,
            status_online: Color::Reset,
            status_away: Color::Reset,
            status_dnd: Color::Reset,
            status_offline: Color::Reset,
            error: Color::Reset,
            nick_palette: [Color::Reset; 6],
        }
    }

    /// Returns a deterministic nickname color for `author` using FNV-1a hashing.
    #[must_use]
    pub fn nick_color(&self, author: &str) -> Color {
        self.nick_palette[nick_color_index(author, self.nick_palette.len())]
    }

    /// Returns the border style for a card/pane based on focus state.
    #[must_use]
    pub fn border_style(&self, focused: bool) -> Style {
        if focused {
            Style::default().fg(self.border_active)
        } else {
            Style::default().fg(self.border_inactive)
        }
    }

    /// Returns the title style for a card/pane based on focus state.
    #[must_use]
    pub fn title_style(&self, focused: bool) -> Style {
        if focused {
            Style::default()
                .fg(self.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(self.text_muted)
        }
    }

    /// Returns a high-contrast pill badge style using `bg` and `badge_fg` (or `REVERSED` in `NO_COLOR`).
    #[must_use]
    pub fn badge_style(&self, bg: Color) -> Style {
        if self.monochrome {
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default()
                .bg(bg)
                .fg(self.badge_fg)
                .add_modifier(Modifier::BOLD)
        }
    }

    /// Returns a high-contrast pill badge style (`bg = accent, fg = badge_fg`, or `REVERSED` in `NO_COLOR`).
    #[must_use]
    pub fn pill_style(&self) -> Style {
        self.badge_style(self.accent)
    }

    /// Returns the active list-item selection style (uses `REVERSED` in `NO_COLOR` mode).
    #[must_use]
    pub fn selection_style(&self) -> Style {
        if self.monochrome {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().bg(self.selection_bg).fg(self.selection_fg)
        }
    }

    /// Returns a background-only [`Style`] for `surface`, or an empty style in monochrome mode
    /// or when `surface` is `None`.
    #[must_use]
    pub const fn surface_style(&self, surface: Option<Color>) -> Style {
        if self.monochrome {
            return Style::new();
        }
        match surface {
            Some(bg) => Style::new().bg(bg),
            None => Style::new(),
        }
    }

    /// Returns `true` when an elevated overlay surface color is active (and not monochrome).
    #[must_use]
    pub const fn has_elevated_surface(&self) -> bool {
        !self.monochrome && self.surface_elevated.is_some()
    }

    /// Returns `true` when an input surface color is active (and not monochrome).
    #[must_use]
    pub const fn has_input_surface(&self) -> bool {
        !self.monochrome && self.surface_input.is_some()
    }

    /// Returns `true` when a secondary panel surface color is active (and not monochrome).
    #[must_use]
    pub const fn has_panel_surface(&self) -> bool {
        !self.monochrome && self.surface_panel.is_some()
    }
}

/// Resolves the canonical custom theme name for `/theme edit [explicit]` against `registry`.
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
    kerm_app::theme::resolve_theme_edit_target(
        registry.as_palette_registry(),
        active_name,
        explicit,
    )
}

/// Converts a [`ThemeFileOutcome`] into `(BannerKind, locale_key_suffix, value)` for TUI banners.
///
/// `locale_key_suffix` is one of `"created"`, `"opened"`, `"already_exists"`, `"not_found"`,
/// or `"open_failed"`. Paths are shortened for 80-column banner display.
#[must_use]
pub fn theme_file_outcome_banner_parts(
    outcome: ThemeFileOutcome,
) -> (BannerKind, &'static str, String) {
    match outcome {
        ThemeFileOutcome::Created { path, .. } => (
            BannerKind::Info,
            "created",
            crate::shorten_path_display(&path.display().to_string(), 48),
        ),
        ThemeFileOutcome::Opened(path) => (
            BannerKind::Info,
            "opened",
            crate::shorten_path_display(&path.display().to_string(), 48),
        ),
        ThemeFileOutcome::AlreadyExists(name) => (BannerKind::Error, "already_exists", name),
        ThemeFileOutcome::NotFound(name) => (BannerKind::Error, "not_found", name),
        ThemeFileOutcome::Failed(detail) => (BannerKind::Error, "open_failed", detail),
    }
}
