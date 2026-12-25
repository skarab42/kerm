//! Pure-Rust PNG portrait loader (`zune-png`) for loopback demo Halfblocks video.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use kerm_meet_media::{MAX_VIDEO_HEIGHT, MAX_VIDEO_WIDTH};
use kerm_tui::RgbaFrame;
use tracing::warn;
use zune_png::zune_core::{
    colorspace::ColorSpace, options::DecoderOptions, result::DecodingResult,
};

/// Maximum PNG file size loaded for a loopback demo portrait (2 `MiB`).
pub(super) const MAX_DEMO_PNG_BYTES: u64 = 2 * 1024 * 1024;

/// Loads all valid `.png` portraits from `dir` on a blocking thread.
pub(super) async fn load_portraits_async(dir: Option<PathBuf>) -> BTreeMap<String, RgbaFrame> {
    let Some(path) = dir else {
        return BTreeMap::new();
    };
    match tokio::task::spawn_blocking(move || load_demo_portraits(&path)).await {
        Ok(map) => map,
        Err(err) => {
            warn!(error = %err, "failed to load loopback demo portraits");
            BTreeMap::new()
        }
    }
}

/// Looks up a portrait by lowercase participant nick, falling back to the first available PNG.
pub(super) fn lookup_portrait<'a>(
    portraits: &'a BTreeMap<String, RgbaFrame>,
    nick: &str,
) -> Option<&'a RgbaFrame> {
    let key = nick.trim().to_ascii_lowercase();
    portraits.get(&key).or_else(|| portraits.values().next())
}

/// Loads all valid `.png` portraits from `dir` keyed by lowercase file stem.
pub(super) fn load_demo_portraits(dir: &Path) -> BTreeMap<String, RgbaFrame> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(dir),
                error = %err,
                "cannot read demo video directory"
            );
            return BTreeMap::new();
        }
    };
    let mut portraits = BTreeMap::new();
    for entry_res in entries {
        let entry = match entry_res {
            Ok(entry) => entry,
            Err(err) => {
                warn!(
                    filename = %kerm_core::log_filename(dir),
                    error = %err,
                    "skipping unreadable directory entry"
                );
                continue;
            }
        };
        if let Some((stem, frame)) = load_single_portrait(&entry.path()) {
            portraits.insert(stem, frame);
        }
    }
    portraits
}

fn load_single_portrait(path: &Path) -> Option<(String, RgbaFrame)> {
    let is_png = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
    if !is_png {
        return None;
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)?;
    let bytes = read_bounded_png(path)?;
    match decode_png_bytes(&bytes) {
        Ok(frame) => Some((stem, frame)),
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                error = %err,
                "skipping invalid demo portrait PNG"
            );
            None
        }
    }
}

fn read_bounded_png(path: &Path) -> Option<Vec<u8>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            warn!(
                filename = %kerm_core::log_filename(path),
                error = %err,
                "failed to open demo portrait PNG"
            );
            return None;
        }
    };
    let mut bytes = Vec::new();
    if let Err(err) = file.take(MAX_DEMO_PNG_BYTES + 1).read_to_end(&mut bytes) {
        warn!(
            filename = %kerm_core::log_filename(path),
            error = %err,
            "failed to read demo portrait PNG"
        );
        return None;
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_DEMO_PNG_BYTES {
        warn!(
            filename = %kerm_core::log_filename(path),
            max_bytes = MAX_DEMO_PNG_BYTES,
            "skipping oversized demo portrait PNG"
        );
        return None;
    }
    Some(bytes)
}

/// Decodes a PNG byte slice into an RGBA8 [`RgbaFrame`] using `zune-png`.
pub(super) fn decode_png_bytes(bytes: &[u8]) -> Result<RgbaFrame, String> {
    let options = DecoderOptions::default()
        .png_set_add_alpha_channel(true)
        .png_set_strip_to_8bit(true);
    let mut png = zune_png::PngDecoder::new_with_options(Cursor::new(bytes), options);
    png.decode_headers()
        .map_err(|err| format!("PNG header decode failed: {err}"))?;
    let (w, h) = png
        .dimensions()
        .ok_or_else(|| "PNG dimensions missing".to_owned())?;
    let width = u32::try_from(w).unwrap_or(0);
    let height = u32::try_from(h).unwrap_or(0);
    if width == 0 || height == 0 || width > MAX_VIDEO_WIDTH || height > MAX_VIDEO_HEIGHT {
        return Err(format!("PNG dimensions {width}x{height} out of bounds"));
    }
    let result = png
        .decode()
        .map_err(|err| format!("PNG pixel decode failed: {err}"))?;
    let raw = match result {
        DecodingResult::U8(buf) => buf,
        DecodingResult::U16(buf) => buf.into_iter().map(|v| (v >> 8) as u8).collect(),
        _ => return Err("unsupported PNG bit depth".to_owned()),
    };
    let cs = png.colorspace().unwrap_or(ColorSpace::RGBA);
    let rgba = convert_pixels_to_rgba8(&raw, cs)?;
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "decoded RGBA byte length {} does not match expected {expected}",
            rgba.len()
        ));
    }
    Ok(RgbaFrame {
        width,
        height,
        rgba,
    })
}

fn convert_pixels_to_rgba8(raw: &[u8], cs: ColorSpace) -> Result<Vec<u8>, String> {
    match cs {
        ColorSpace::RGBA => Ok(raw.to_vec()),
        ColorSpace::RGB => Ok(raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect()),
        ColorSpace::Luma => Ok(raw.iter().flat_map(|&y| [y, y, y, 255]).collect()),
        ColorSpace::LumaA => Ok(raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[y, a]| [y, y, y, a])
            .collect()),
        other => Err(format!("unsupported PNG colorspace: {other:?}")),
    }
}
