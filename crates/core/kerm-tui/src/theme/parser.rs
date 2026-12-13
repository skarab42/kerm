//! TOML parsing and color-token resolution for custom user themes.

use std::{collections::BTreeMap, fs, path::Path, str::FromStr};

use ratatui::style::Color;
use serde::Deserialize;
use tracing::warn;

use super::{Theme, ThemePreset, custom::normalize_custom_theme_name};

/// Raw deserialized schema for `<config_dir>/kerm/themes/<name>.toml`.
#[derive(Debug, Default, Deserialize)]
struct ThemeFile {
    base: Option<String>,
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
pub(super) fn load_custom_theme_file(path: &Path, custom: &mut BTreeMap<String, Theme>) {
    let Some(raw_stem) = path.file_stem().and_then(|s| s.to_str()) else {
        warn!(path = %path.display(), "skipping custom theme with non-UTF-8 filename");
        return;
    };
    let Some(name) = normalize_custom_theme_name(raw_stem) else {
        warn!(
            path = %path.display(),
            stem = raw_stem,
            "skipping custom theme with reserved or invalid name"
        );
        return;
    };
    if custom.contains_key(&name) {
        warn!(
            path = %path.display(),
            theme = name.as_str(),
            "skipping duplicate custom theme name"
        );
        return;
    }
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) => {
            warn!(path = %path.display(), error = %err, "failed to read custom theme; skipping");
            return;
        }
    };
    let parsed: ThemeFile = match toml::from_str(&raw) {
        Ok(file) => file,
        Err(err) => {
            warn!(path = %path.display(), error = %err, "malformed custom theme TOML; skipping");
            return;
        }
    };
    if let Some(theme) = build_theme_from_file(&parsed, path) {
        custom.insert(name, theme);
    }
}

fn build_theme_from_file(file: &ThemeFile, path: &Path) -> Option<Theme> {
    let base_preset = file.base.as_deref().map_or(ThemePreset::Charm, |raw| {
        ThemePreset::parse_name(raw).unwrap_or_else(|| {
            warn!(
                path = %path.display(),
                base = raw,
                "unknown base preset in custom theme; falling back to charm"
            );
            ThemePreset::Charm
        })
    });
    let mut theme = Theme::from_preset(base_preset);
    apply_surface_tokens(&mut theme, file, path)?;
    apply_semantic_tokens(&mut theme, file, path)?;
    if let Some(raw_palette) = file.nick_palette.as_deref()
        && let Some(palette) = parse_nick_palette(raw_palette, path)
    {
        theme.nick_palette = palette;
    }
    Some(theme)
}

fn apply_surface_tokens(theme: &mut Theme, file: &ThemeFile, path: &Path) -> Option<()> {
    let pairs: [(&mut Color, Option<&str>, &str); 10] = [
        (&mut theme.accent, file.accent.as_deref(), "accent"),
        (
            &mut theme.accent_secondary,
            file.accent_secondary.as_deref(),
            "accent_secondary",
        ),
        (&mut theme.badge_fg, file.badge_fg.as_deref(), "badge_fg"),
        (
            &mut theme.border_active,
            file.border_active.as_deref(),
            "border_active",
        ),
        (
            &mut theme.border_inactive,
            file.border_inactive.as_deref(),
            "border_inactive",
        ),
        (&mut theme.divider, file.divider.as_deref(), "divider"),
        (&mut theme.text, file.text.as_deref(), "text"),
        (
            &mut theme.text_muted,
            file.text_muted.as_deref(),
            "text_muted",
        ),
        (
            &mut theme.selection_bg,
            file.selection_bg.as_deref(),
            "selection_bg",
        ),
        (
            &mut theme.selection_fg,
            file.selection_fg.as_deref(),
            "selection_fg",
        ),
    ];
    for (target, raw, field) in pairs {
        apply_color(target, raw, field, path)?;
    }
    Some(())
}

fn apply_semantic_tokens(theme: &mut Theme, file: &ThemeFile, path: &Path) -> Option<()> {
    let pairs: [(&mut Color, Option<&str>, &str); 7] = [
        (
            &mut theme.badge_unread,
            file.badge_unread.as_deref(),
            "badge_unread",
        ),
        (
            &mut theme.badge_mention,
            file.badge_mention.as_deref(),
            "badge_mention",
        ),
        (
            &mut theme.status_online,
            file.status_online.as_deref(),
            "status_online",
        ),
        (
            &mut theme.status_away,
            file.status_away.as_deref(),
            "status_away",
        ),
        (
            &mut theme.status_dnd,
            file.status_dnd.as_deref(),
            "status_dnd",
        ),
        (
            &mut theme.status_offline,
            file.status_offline.as_deref(),
            "status_offline",
        ),
        (&mut theme.error, file.error.as_deref(), "error"),
    ];
    for (target, raw, field) in pairs {
        apply_color(target, raw, field, path)?;
    }
    Some(())
}

fn apply_color(target: &mut Color, raw: Option<&str>, field: &str, path: &Path) -> Option<()> {
    let Some(raw) = raw else {
        return Some(());
    };
    match Color::from_str(raw.trim()) {
        Ok(color) => {
            *target = color;
            Some(())
        }
        Err(err) => {
            warn!(
                path = %path.display(),
                field,
                value = raw,
                error = %err,
                "invalid color in custom theme; skipping theme"
            );
            None
        }
    }
}

fn parse_nick_palette(raw: &[String], path: &Path) -> Option<[Color; 6]> {
    if raw.is_empty() {
        warn!(
            path = %path.display(),
            "empty nick_palette in custom theme; using base nick_palette"
        );
        return None;
    }
    let mut parsed = Vec::with_capacity(raw.len());
    for entry in raw {
        match Color::from_str(entry.trim()) {
            Ok(color) => parsed.push(color),
            Err(err) => {
                warn!(
                    path = %path.display(),
                    value = entry.as_str(),
                    error = %err,
                    "invalid color in nick_palette; using base nick_palette"
                );
                return None;
            }
        }
    }
    Some(std::array::from_fn(|idx| parsed[idx % parsed.len()]))
}
