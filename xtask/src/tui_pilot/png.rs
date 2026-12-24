//! Minimal pure-Rust RGB PNG encoder using `flate2` and `crc32fast`.

use std::{fs, io::Write, path::Path};

use flate2::{Compression, write::ZlibEncoder};

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Encode an RGB24 pixel buffer (`width * height * 3` bytes) into a PNG byte vector.
pub(crate) fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let expected = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| "PNG dimensions overflow".to_owned())?;
    if rgb.len() != expected {
        return Err(format!(
            "RGB buffer length mismatch: expected {expected}, got {}",
            rgb.len()
        ));
    }

    let compressed = compress_scanlines(width, height, rgb)?;
    let mut out = Vec::with_capacity(PNG_SIGNATURE.len() + compressed.len() + 64);
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // 8-bit depth
    ihdr[9] = 2; // Truecolor RGB
    write_chunk(&mut out, *b"IHDR", &ihdr)?;
    write_chunk(&mut out, *b"IDAT", &compressed)?;
    write_chunk(&mut out, *b"IEND", &[])?;
    Ok(out)
}

/// Write an RGB24 pixel buffer to a PNG file on disk, creating parent directories if needed.
pub(crate) fn write_rgb_png(
    path: &Path,
    width: u32,
    height: u32,
    rgb: &[u8],
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create directory `{}`: {err}", parent.display()))?;
    }
    let bytes = encode_rgb_png(width, height, rgb)?;
    fs::write(path, bytes).map_err(|err| format!("failed to write PNG `{}`: {err}", path.display()))
}

fn compress_scanlines(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let row_bytes = usize::try_from(width)
        .ok()
        .and_then(|w| w.checked_mul(3))
        .ok_or_else(|| "PNG row width overflow".to_owned())?;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    for row in 0..usize::try_from(height).map_err(|_| "height overflow".to_owned())? {
        let start = row * row_bytes;
        let end = start + row_bytes;
        encoder
            .write_all(&[0u8])
            .and_then(|()| encoder.write_all(&rgb[start..end]))
            .map_err(|err| format!("failed to compress PNG scanline: {err}"))?;
    }
    encoder
        .finish()
        .map_err(|err| format!("failed to finalize PNG zlib stream: {err}"))
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) -> Result<(), String> {
    let len = u32::try_from(data.len()).map_err(|_| "PNG chunk exceeds u32 length".to_owned())?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);

    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&chunk_type);
    hasher.update(data);
    out.extend_from_slice(&hasher.finalize().to_be_bytes());
    Ok(())
}
