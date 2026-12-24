//! Terminal color resolution and WCAG 2.1 contrast ratio analysis.

use std::collections::BTreeMap;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use vt100::{Cell, Color, Screen};

/// Simulated terminal background palette for resolving `Color::Default`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThemeBg {
    /// Modern dark terminal background (similar to Windows Terminal / Ghostty dark).
    #[default]
    Dark,
    /// Modern light terminal background.
    Light,
}

/// RGB triple (`[r, g, b]`).
pub(crate) type Rgb = [u8; 3];

/// Resolved foreground and background colors for a single cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedColors {
    /// Foreground RGB color.
    pub(crate) fg: Rgb,
    /// Background RGB color.
    pub(crate) bg: Rgb,
}

/// One distinct `(fg, bg)` color pair observed on screen with its WCAG contrast ratio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ContrastPair {
    /// Hex foreground color (e.g. `#e5e7eb`).
    pub(crate) fg: String,
    /// Hex background color (e.g. `#111318`).
    pub(crate) bg: String,
    /// WCAG 2.1 contrast ratio (`1.0` to `21.0`), rounded to 2 decimals.
    pub(crate) ratio: f64,
    /// Number of visible non-whitespace cells using this pair.
    pub(crate) cells: usize,
    /// Sample snippet of characters using this pair.
    pub(crate) sample: String,
    /// Whether this pair meets WCAG AA normal text (`>= 4.5`).
    pub(crate) passes_aa: bool,
    /// Whether this pair meets WCAG AAA normal text (`>= 7.0`).
    pub(crate) passes_aaa: bool,
}

/// Summary WCAG 2.1 contrast report across all visible non-space cells on screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ContrastReport {
    /// Simulated terminal background used for `Color::Default`.
    pub(crate) theme_bg: ThemeBg,
    /// Total visible non-whitespace cells analyzed.
    pub(crate) total_text_cells: usize,
    /// Distinct `(fg, bg)` pairs below WCAG AA (`< 4.5`).
    pub(crate) failing_aa_pairs: usize,
    /// Lowest WCAG contrast ratio observed across all text cells.
    pub(crate) min_ratio: f64,
    /// Worst-contrast pairs sorted ascending by ratio (capped to 12 entries).
    pub(crate) lowest_pairs: Vec<ContrastPair>,
}

const DARK_BG: Rgb = [17, 19, 24];
const DARK_FG: Rgb = [229, 231, 235];
const LIGHT_BG: Rgb = [250, 250, 252];
const LIGHT_FG: Rgb = [24, 24, 27];

const ANSI_DARK: [Rgb; 16] = [
    [24, 24, 27],
    [239, 68, 68],
    [34, 197, 94],
    [234, 179, 8],
    [59, 130, 246],
    [168, 85, 247],
    [6, 182, 212],
    [229, 231, 235],
    [113, 113, 122],
    [248, 113, 113],
    [74, 222, 128],
    [250, 204, 21],
    [96, 165, 250],
    [192, 132, 252],
    [34, 211, 238],
    [250, 250, 250],
];

const ANSI_LIGHT: [Rgb; 16] = [
    [24, 24, 27],
    [220, 38, 38],
    [22, 163, 74],
    [202, 138, 4],
    [37, 99, 235],
    [147, 51, 234],
    [8, 145, 178],
    [113, 113, 122],
    [82, 82, 91],
    [239, 68, 68],
    [34, 197, 94],
    [217, 119, 6],
    [59, 130, 246],
    [168, 85, 247],
    [6, 182, 212],
    [244, 244, 245],
];

/// Default background color for the chosen theme.
pub(crate) const fn default_bg(theme: ThemeBg) -> Rgb {
    match theme {
        ThemeBg::Dark => DARK_BG,
        ThemeBg::Light => LIGHT_BG,
    }
}

/// Resolve a cell's effective foreground and background RGB colors (accounting for `inverse` and `dim`).
pub(crate) fn resolve_cell_colors(cell: &Cell, theme: ThemeBg) -> ResolvedColors {
    let mut fg = resolve_color(cell.fgcolor(), true, theme);
    let mut bg = resolve_color(cell.bgcolor(), false, theme);
    if cell.inverse() {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.dim() {
        fg = blend_rgb(fg, bg, 0.55);
    }
    ResolvedColors { fg, bg }
}

/// Resolve a `vt100::Color` into concrete RGB.
pub(crate) const fn resolve_color(color: Color, is_fg: bool, theme: ThemeBg) -> Rgb {
    match color {
        Color::Default => default_color(is_fg, theme),
        Color::Idx(idx) => resolve_indexed(idx, theme),
        Color::Rgb(r, g, b) => [r, g, b],
    }
}

/// Compute the WCAG 2.1 contrast ratio (`1.0..=21.0`) between two sRGB colors.
pub(crate) fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let lum_a = relative_luminance(a) + 0.05;
    let lum_b = relative_luminance(b) + 0.05;
    lum_a.max(lum_b) / lum_a.min(lum_b)
}

/// Analyze all visible text cells in `screen` and produce a WCAG contrast report.
pub(crate) fn analyze_screen_contrast(screen: &Screen, theme: ThemeBg) -> ContrastReport {
    let (rows, cols) = screen.size();
    let mut groups: BTreeMap<(Rgb, Rgb), (usize, String)> = BTreeMap::new();
    let mut total_text_cells = 0usize;

    for row in 0..rows.get() {
        for col in 0..cols.get() {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let text = cell.contents();
            if text.is_empty() || text.chars().all(char::is_whitespace) || is_box_drawing_only(text)
            {
                continue;
            }
            total_text_cells += 1;
            let colors = resolve_cell_colors(cell, theme);
            let entry = groups.entry((colors.fg, colors.bg)).or_default();
            entry.0 += 1;
            if entry.1.chars().count() < 24 {
                entry.1.push_str(text);
            }
        }
    }

    build_report(theme, total_text_cells, groups)
}

fn build_report(
    theme: ThemeBg,
    total_text_cells: usize,
    groups: BTreeMap<(Rgb, Rgb), (usize, String)>,
) -> ContrastReport {
    let mut pairs: Vec<ContrastPair> = groups
        .into_iter()
        .map(|((fg, bg), (cells, sample))| {
            let raw_ratio = contrast_ratio(fg, bg);
            let ratio = (raw_ratio * 100.0).round() / 100.0;
            ContrastPair {
                fg: format_hex(fg),
                bg: format_hex(bg),
                ratio,
                cells,
                sample,
                passes_aa: raw_ratio >= 4.5,
                passes_aaa: raw_ratio >= 7.0,
            }
        })
        .collect();

    pairs.sort_by(|a, b| a.ratio.total_cmp(&b.ratio));
    let failing_aa_pairs = pairs.iter().filter(|pair| !pair.passes_aa).count();
    let min_ratio = pairs.first().map_or(21.0, |pair| pair.ratio);
    pairs.truncate(12);

    ContrastReport {
        theme_bg: theme,
        total_text_cells,
        failing_aa_pairs,
        min_ratio,
        lowest_pairs: pairs,
    }
}

const fn default_color(is_fg: bool, theme: ThemeBg) -> Rgb {
    match (is_fg, theme) {
        (true, ThemeBg::Dark) => DARK_FG,
        (false, ThemeBg::Dark) => DARK_BG,
        (true, ThemeBg::Light) => LIGHT_FG,
        (false, ThemeBg::Light) => LIGHT_BG,
    }
}

const fn resolve_indexed(idx: u8, theme: ThemeBg) -> Rgb {
    if idx < 16 {
        let palette = match theme {
            ThemeBg::Dark => &ANSI_DARK,
            ThemeBg::Light => &ANSI_LIGHT,
        };
        return palette[idx as usize];
    }
    if idx < 232 {
        let cube = idx - 16;
        let r = cube / 36;
        let g = (cube % 36) / 6;
        let b = cube % 6;
        return [cube_channel(r), cube_channel(g), cube_channel(b)];
    }
    let level = 8 + (idx - 232) * 10;
    [level, level, level]
}

const fn cube_channel(step: u8) -> u8 {
    if step == 0 { 0 } else { 55 + step * 40 }
}

fn relative_luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|channel| {
        let normalized = f64::from(channel) / 255.0;
        if normalized > 0.04045 {
            ((normalized + 0.055) / 1.055).powf(2.4)
        } else {
            normalized / 12.92
        }
    });
    0.0722f64.mul_add(b, 0.2126f64.mul_add(r, 0.7152 * g))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "blended channel is clamped to 0.0..=255.0 before rounding to u8"
)]
fn blend_rgb(fg: Rgb, bg: Rgb, alpha: f64) -> Rgb {
    let inv = 1.0 - alpha;
    [
        f64::from(fg[0])
            .mul_add(alpha, f64::from(bg[0]) * inv)
            .clamp(0.0, 255.0)
            .round() as u8,
        f64::from(fg[1])
            .mul_add(alpha, f64::from(bg[1]) * inv)
            .clamp(0.0, 255.0)
            .round() as u8,
        f64::from(fg[2])
            .mul_add(alpha, f64::from(bg[2]) * inv)
            .clamp(0.0, 255.0)
            .round() as u8,
    ]
}

fn is_box_drawing_only(text: &str) -> bool {
    text.chars().all(|c| matches!(c, '\u{2500}'..='\u{259F}'))
}

fn format_hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}
