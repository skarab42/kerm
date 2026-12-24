//! Perceptual (APCA-W3) and WCAG 2.x contrast calculations for sRGB colors.
//!
//! Used to calibrate and verify built-in [`super::ThemePalette`] presets against
//! `kerm`'s 3-tier APCA contrast contract (`Lc >= 75` body, `Lc >= 60`
//! metadata/icons, `18 <= Lc <= 30` structural `1px` dividers, and WCAG `>= 3:1` /
//! `Lc >= 45` focus rings). Custom user `.toml` themes are never rejected by these checks.

use super::Rgb;

const APCA_BLACK_THRESHOLD: f64 = 0.022;
const APCA_BLACK_CLAMP: f64 = 1.414;
const APCA_DELTA_Y_MIN: f64 = 0.0005;
const APCA_LO_CLIP: f64 = 0.1;
const APCA_LO_OFFSET: f64 = 0.027;
const APCA_SCALE_BOW: f64 = 1.14;
const APCA_SCALE_WOB: f64 = 1.14;
const APCA_NORM_BG: f64 = 0.56;
const APCA_NORM_TXT: f64 = 0.57;
const APCA_REV_BG: f64 = 0.65;
const APCA_REV_TXT: f64 = 0.62;

/// Computes the signed APCA-W3 (SAPC `0.0.98G-4g`) lightness contrast `Lc`
/// for `foreground` text/stroke over `background`.
///
/// Positive values indicate dark-on-light polarity; negative values indicate
/// light-on-dark polarity. Use `.abs()` to compare against magnitude thresholds.
#[must_use]
pub fn apca_lc(foreground: Rgb, background: Rgb) -> f64 {
    let y_txt = apca_luminance(foreground);
    let y_bg = apca_luminance(background);

    if (y_bg - y_txt).abs() < APCA_DELTA_Y_MIN {
        return 0.0;
    }

    if y_bg > y_txt {
        let sapc = (y_bg.powf(APCA_NORM_BG) - y_txt.powf(APCA_NORM_TXT)) * APCA_SCALE_BOW;
        if sapc < APCA_LO_CLIP {
            0.0
        } else {
            (sapc - APCA_LO_OFFSET) * 100.0
        }
    } else {
        let sapc = (y_bg.powf(APCA_REV_BG) - y_txt.powf(APCA_REV_TXT)) * APCA_SCALE_WOB;
        if sapc > -APCA_LO_CLIP {
            0.0
        } else {
            (sapc + APCA_LO_OFFSET) * 100.0
        }
    }
}

/// Computes the WCAG 2.x relative-luminance contrast ratio in `1.0..=21.0`.
#[must_use]
pub fn wcag_contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = wcag_luminance(a);
    let lb = wcag_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Returns `true` when `rgb` is pure `#000000` or pure `#FFFFFF`.
#[must_use]
pub const fn is_pure_black_or_white(rgb: Rgb) -> bool {
    (rgb.r == 0 && rgb.g == 0 && rgb.b == 0) || (rgb.r == 255 && rgb.g == 255 && rgb.b == 255)
}

fn apca_luminance(rgb: Rgb) -> f64 {
    let r = (f64::from(rgb.r) / 255.0).powf(2.4);
    let g = (f64::from(rgb.g) / 255.0).powf(2.4);
    let b = (f64::from(rgb.b) / 255.0).powf(2.4);
    let y = 0.072_175_0_f64.mul_add(b, 0.715_152_2_f64.mul_add(g, 0.212_672_9 * r));
    if y < APCA_BLACK_THRESHOLD {
        y + (APCA_BLACK_THRESHOLD - y).powf(APCA_BLACK_CLAMP)
    } else {
        y
    }
}

fn wcag_luminance(rgb: Rgb) -> f64 {
    let r = srgb_to_linear(rgb.r);
    let g = srgb_to_linear(rgb.g);
    let b = srgb_to_linear(rgb.b);
    0.0722_f64.mul_add(b, 0.7152_f64.mul_add(g, 0.2126 * r))
}

fn srgb_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
