//! TOML deserialization and palette assembly for custom user themes.

use std::{collections::BTreeMap, path::Path};

use serde::Deserialize;
use tracing::warn;

use super::{
    ThemeColor, ThemePalette, ThemePreset, color::parse_color, normalize_custom_theme_name,
};
use crate::custom_file::read_custom_toml_entry;

/// Raw deserialized schema for `<config_dir>/kerm/themes/<name>.toml`.
#[derive(Debug, Default, Deserialize)]
struct ThemeFile {
    is_light: Option<bool>,
    surface_bg: Option<String>,
    surface_fg: Option<String>,
    surface_base: Option<String>,
    surface_panel: Option<String>,
    surface_input: Option<String>,
    surface_elevated: Option<String>,
    accent: Option<String>,
    accent_secondary: Option<String>,
    badge_fg: Option<String>,
    border_active: Option<String>,
    border_inactive: Option<String>,
    divider: Option<String>,
    text: Option<String>,
    text_muted: Option<String>,
    selection_bg: Option<String>,
    selection_fg: Option<String>,
    badge_unread: Option<String>,
    badge_mention: Option<String>,
    status_online: Option<String>,
    status_away: Option<String>,
    status_dnd: Option<String>,
    status_offline: Option<String>,
    error: Option<String>,
    nick_palette: Option<Vec<String>>,
}

/// Loads and validates a single custom `.toml` theme file into `custom`.
pub(super) fn load_custom_palette_file(path: &Path, custom: &mut BTreeMap<String, ThemePalette>) {
    let Some((name, raw)) =
        read_custom_toml_entry(path, custom, normalize_custom_theme_name, "theme")
    else {
        return;
    };
    let parsed: ThemeFile = match toml::from_str(&raw) {
        Ok(file) => file,
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                error = %err,
                "malformed custom theme TOML; skipping"
            );
            return;
        }
    };
    if let Some(palette) = build_palette_from_file(&parsed, path) {
        custom.insert(name, palette);
    }
}

fn build_palette_from_file(file: &ThemeFile, path: &Path) -> Option<ThemePalette> {
    let base_preset = if file.is_light == Some(true) {
        ThemePreset::KermLight
    } else {
        ThemePreset::Kerm
    };
    let mut palette = ThemePalette::from_preset(base_preset);
    if let Some(is_light) = file.is_light {
        palette.is_light = is_light;
    }
    apply_optional_color(
        &mut palette.surface_bg,
        file.surface_bg.as_deref(),
        "surface_bg",
        path,
    )?;
    apply_optional_color(
        &mut palette.surface_fg,
        file.surface_fg.as_deref(),
        "surface_fg",
        path,
    )?;
    apply_elevation_tokens(&mut palette, file, path)?;
    apply_surface_tokens(&mut palette, file, path)?;
    apply_semantic_tokens(&mut palette, file, path)?;
    match file.nick_palette.as_deref() {
        Some(raw_palette) => {
            if let Some(parsed) = parse_nick_palette(raw_palette, path) {
                palette.nick_palette = parsed;
            }
        }
        None => {
            warn!(
                filename = %kerm_core::log_filename(path),
                field = "nick_palette",
                "missing color token in custom theme; using default"
            );
        }
    }
    Some(palette)
}

fn apply_surface_tokens(palette: &mut ThemePalette, file: &ThemeFile, path: &Path) -> Option<()> {
    let pairs: [(&mut ThemeColor, Option<&str>, &str); 10] = [
        (&mut palette.accent, file.accent.as_deref(), "accent"),
        (
            &mut palette.accent_secondary,
            file.accent_secondary.as_deref(),
            "accent_secondary",
        ),
        (&mut palette.badge_fg, file.badge_fg.as_deref(), "badge_fg"),
        (
            &mut palette.border_active,
            file.border_active.as_deref(),
            "border_active",
        ),
        (
            &mut palette.border_inactive,
            file.border_inactive.as_deref(),
            "border_inactive",
        ),
        (&mut palette.divider, file.divider.as_deref(), "divider"),
        (&mut palette.text, file.text.as_deref(), "text"),
        (
            &mut palette.text_muted,
            file.text_muted.as_deref(),
            "text_muted",
        ),
        (
            &mut palette.selection_bg,
            file.selection_bg.as_deref(),
            "selection_bg",
        ),
        (
            &mut palette.selection_fg,
            file.selection_fg.as_deref(),
            "selection_fg",
        ),
    ];
    for (target, raw, field) in pairs {
        apply_color(target, raw, field, path)?;
    }
    Some(())
}

fn apply_semantic_tokens(palette: &mut ThemePalette, file: &ThemeFile, path: &Path) -> Option<()> {
    let pairs: [(&mut ThemeColor, Option<&str>, &str); 7] = [
        (
            &mut palette.badge_unread,
            file.badge_unread.as_deref(),
            "badge_unread",
        ),
        (
            &mut palette.badge_mention,
            file.badge_mention.as_deref(),
            "badge_mention",
        ),
        (
            &mut palette.status_online,
            file.status_online.as_deref(),
            "status_online",
        ),
        (
            &mut palette.status_away,
            file.status_away.as_deref(),
            "status_away",
        ),
        (
            &mut palette.status_dnd,
            file.status_dnd.as_deref(),
            "status_dnd",
        ),
        (
            &mut palette.status_offline,
            file.status_offline.as_deref(),
            "status_offline",
        ),
        (&mut palette.error, file.error.as_deref(), "error"),
    ];
    for (target, raw, field) in pairs {
        apply_color(target, raw, field, path)?;
    }
    Some(())
}

fn apply_elevation_tokens(palette: &mut ThemePalette, file: &ThemeFile, path: &Path) -> Option<()> {
    apply_optional_surface_elevation(
        &mut palette.surface_base,
        file.surface_base.as_deref(),
        "surface_base",
        path,
    )?;
    apply_optional_surface_elevation(
        &mut palette.surface_panel,
        file.surface_panel.as_deref(),
        "surface_panel",
        path,
    )?;
    apply_optional_surface_elevation(
        &mut palette.surface_input,
        file.surface_input.as_deref(),
        "surface_input",
        path,
    )?;
    apply_optional_surface_elevation(
        &mut palette.surface_elevated,
        file.surface_elevated.as_deref(),
        "surface_elevated",
        path,
    )?;
    Some(())
}

fn apply_optional_surface_elevation(
    target: &mut Option<ThemeColor>,
    raw: Option<&str>,
    field: &str,
    path: &Path,
) -> Option<()> {
    let Some(raw) = raw else {
        return Some(());
    };
    match parse_color(raw) {
        Ok(ThemeColor::Reset) => {
            *target = None;
            Some(())
        }
        Ok(color) => {
            *target = Some(color);
            Some(())
        }
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                field,
                value = raw,
                error = %err,
                "invalid color in custom theme; skipping theme"
            );
            None
        }
    }
}

fn apply_optional_color(
    target: &mut ThemeColor,
    raw: Option<&str>,
    field: &str,
    path: &Path,
) -> Option<()> {
    let Some(raw) = raw else {
        return Some(());
    };
    apply_color(target, Some(raw), field, path)
}

fn apply_color(target: &mut ThemeColor, raw: Option<&str>, field: &str, path: &Path) -> Option<()> {
    let Some(raw) = raw else {
        warn!(
            filename = %kerm_core::log_filename(path),
            field,
            "missing color token in custom theme; using default"
        );
        return Some(());
    };
    match parse_color(raw) {
        Ok(color) => {
            *target = color;
            Some(())
        }
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                field,
                value = raw,
                error = %err,
                "invalid color in custom theme; skipping theme"
            );
            None
        }
    }
}

fn parse_nick_palette(raw: &[String], path: &Path) -> Option<[ThemeColor; 6]> {
    if raw.is_empty() {
        warn!(
            filename = %kerm_core::log_filename(path),
            "empty nick_palette in custom theme; using default nick_palette"
        );
        return None;
    }
    let mut parsed = Vec::with_capacity(raw.len());
    for entry in raw {
        match parse_color(entry) {
            Ok(color) => parsed.push(color),
            Err(err) => {
                warn!(
                    filename = %kerm_core::log_filename(path),
                    value = entry.as_str(),
                    error = %err,
                    "invalid color in nick_palette; using default nick_palette"
                );
                return None;
            }
        }
    }
    Some(std::array::from_fn(|idx| parsed[idx % parsed.len()]))
}
