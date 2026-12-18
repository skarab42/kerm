//! Color-token parsing and TOML formatting for [`ThemeColor`].

use std::fmt;

use super::{NamedColor, Rgb, ThemeColor};

/// Error returned when parsing a color string into a [`ThemeColor`] fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseThemeColorError {
    raw: String,
}

impl fmt::Display for ParseThemeColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid theme color {:?}", self.raw)
    }
}

impl std::error::Error for ParseThemeColorError {}

/// Parses a UI-agnostic [`ThemeColor`] token from a string.
///
/// Accepts `#RGB`, `#RRGGBB`, `#RRGGBBAA` (alpha ignored), named ANSI colors, `"0"`..`"255"`,
/// and `"reset"`.
///
/// # Errors
///
/// Returns [`ParseThemeColorError`] if `raw` does not match any supported color format.
pub fn parse_color(raw: &str) -> Result<ThemeColor, ParseThemeColorError> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex).ok_or_else(|| ParseThemeColorError {
            raw: raw.to_owned(),
        });
    }
    if let Ok(idx) = trimmed.parse::<u8>() {
        return Ok(ThemeColor::Indexed(idx));
    }
    parse_named_color(trimmed).ok_or_else(|| ParseThemeColorError {
        raw: raw.to_owned(),
    })
}

fn parse_hex_color(hex: &str) -> Option<ThemeColor> {
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        3 => Some(ThemeColor::Rgb(Rgb::new(
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
        ))),
        6 | 8 => {
            if hex.len() == 8 {
                let _ = u8::from_str_radix(&hex[6..8], 16).ok()?;
            }
            Some(ThemeColor::Rgb(Rgb::new(
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
            )))
        }
        _ => None,
    }
}

fn parse_named_color(trimmed: &str) -> Option<ThemeColor> {
    let normalized: String = trimmed
        .chars()
        .filter(|ch| !matches!(ch, '-' | '_' | ' '))
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let named = match normalized.as_str() {
        "reset" => return Some(ThemeColor::Reset),
        "black" => NamedColor::Black,
        "red" => NamedColor::Red,
        "green" => NamedColor::Green,
        "yellow" => NamedColor::Yellow,
        "blue" => NamedColor::Blue,
        "magenta" => NamedColor::Magenta,
        "cyan" => NamedColor::Cyan,
        "gray" | "grey" => NamedColor::Gray,
        "darkgray" | "darkgrey" => NamedColor::DarkGray,
        "lightred" => NamedColor::LightRed,
        "lightgreen" => NamedColor::LightGreen,
        "lightyellow" => NamedColor::LightYellow,
        "lightblue" => NamedColor::LightBlue,
        "lightmagenta" => NamedColor::LightMagenta,
        "lightcyan" => NamedColor::LightCyan,
        "white" => NamedColor::White,
        _ => return None,
    };
    Some(ThemeColor::Named(named))
}

/// Formats a [`ThemeColor`] as a TOML string that round-trips cleanly through [`parse_color`].
#[must_use]
pub fn format_color_toml(color: ThemeColor) -> String {
    match color {
        ThemeColor::Reset => "reset".to_owned(),
        ThemeColor::Rgb(Rgb { r, g, b }) => format!("#{r:02x}{g:02x}{b:02x}"),
        ThemeColor::Indexed(n) => n.to_string(),
        ThemeColor::Named(named) => named_color_str(named).to_owned(),
    }
}

const fn named_color_str(named: NamedColor) -> &'static str {
    match named {
        NamedColor::Black => "black",
        NamedColor::Red => "red",
        NamedColor::Green => "green",
        NamedColor::Yellow => "yellow",
        NamedColor::Blue => "blue",
        NamedColor::Magenta => "magenta",
        NamedColor::Cyan => "cyan",
        NamedColor::Gray => "gray",
        NamedColor::DarkGray => "dark-gray",
        NamedColor::LightRed => "light-red",
        NamedColor::LightGreen => "light-green",
        NamedColor::LightYellow => "light-yellow",
        NamedColor::LightBlue => "light-blue",
        NamedColor::LightMagenta => "light-magenta",
        NamedColor::LightCyan => "light-cyan",
        NamedColor::White => "white",
    }
}
