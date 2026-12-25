//! SHA-256 verification, bounded archive extraction (`.zip` and `.tar.xz`),
//! and atomic binary self-replacement.

use std::{
    ffi::OsStr,
    fs,
    io::{Cursor, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use sha2::{Digest, Sha256};
use tracing::warn;

use super::UpdateError;

/// Maximum permitted downloaded archive size (`128 MiB`).
pub const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;

/// Maximum permitted extracted binary size (`128 MiB`).
pub const MAX_BINARY_BYTES: usize = 128 * 1024 * 1024;

/// Counter for unique temporary staging filenames within a process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Extracts the lowercase 64-character SHA-256 hex digest for `asset_name` from a
/// `.sha256` or multi-line `sha256.sum` document.
#[must_use]
pub fn parse_sha256_sum(content: &str, asset_name: &str) -> Option<String> {
    let non_empty: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    for line in &non_empty {
        let mut parts = line.split_whitespace();
        let Some(hex) = parts.next() else {
            continue;
        };
        if !is_sha256_hex(hex) {
            continue;
        }
        match parts.next() {
            Some(file) if checksum_filename_matches(file, asset_name) => {
                return Some(hex.to_ascii_lowercase());
            }
            None if non_empty.len() == 1 => return Some(hex.to_ascii_lowercase()),
            _ => {}
        }
    }
    None
}

/// Computes the lowercase 64-character SHA-256 hex digest of `bytes`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

/// Verifies that the SHA-256 digest of `bytes` matches `expected_hex`.
///
/// # Errors
///
/// Returns [`UpdateError::ChecksumMismatch`] if the digest does not match.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), UpdateError> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    let actual = sha256_hex(bytes);
    if constant_time_eq_bytes(actual.as_bytes(), expected.as_bytes()) {
        Ok(())
    } else {
        Err(UpdateError::ChecksumMismatch { expected, actual })
    }
}

/// Extracts `binary_name` from a `.zip` archive in memory, rejecting path traversal,
/// symlinks, and binaries larger than [`MAX_BINARY_BYTES`].
///
/// # Errors
///
/// Returns [`UpdateError::Archive`], [`UpdateError::ArchiveTooLarge`], or [`UpdateError::BinaryNotFound`].
pub fn extract_binary_from_zip(bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| UpdateError::Archive(err.to_string()))?;
    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|err| UpdateError::Archive(err.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry
            .name()
            .map_err(|err| UpdateError::Archive(err.to_string()))?
            .into_owned();
        if path_has_unsafe_components(Path::new(&raw_name)) {
            return Err(UpdateError::Archive(format!(
                "unsafe path in zip archive: {raw_name}"
            )));
        }
        if !matches_target_binary_path(Path::new(&raw_name), binary_name) {
            continue;
        }
        if entry.is_symlink() {
            return Err(UpdateError::Archive(format!(
                "refusing symlink entry for '{binary_name}'"
            )));
        }
        return read_bounded(entry, MAX_BINARY_BYTES);
    }
    Err(UpdateError::BinaryNotFound {
        binary: binary_name.to_owned(),
    })
}

/// Extracts `binary_name` from a `.tar.xz` archive in memory, rejecting path traversal,
/// non-regular entries (symlinks/hardlinks), and binaries larger than [`MAX_BINARY_BYTES`].
///
/// # Errors
///
/// Returns [`UpdateError::Archive`], [`UpdateError::ArchiveTooLarge`], or [`UpdateError::BinaryNotFound`].
pub fn extract_binary_from_tar_xz(bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    let xz = lzma_rust2::XzReader::new(Cursor::new(bytes), true);
    let mut archive = tar::Archive::new(xz);
    let entries = archive
        .entries()
        .map_err(|err| UpdateError::Archive(err.to_string()))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|err| UpdateError::Archive(err.to_string()))?;
        let path = entry
            .path()
            .map_err(|err| UpdateError::Archive(err.to_string()))?
            .into_owned();
        if path_has_unsafe_components(&path) {
            return Err(UpdateError::Archive(format!(
                "unsafe path in tar.xz archive: {}",
                path.display()
            )));
        }
        if !matches_target_binary_path(&path, binary_name) {
            continue;
        }
        if !entry.header().entry_type().is_file() {
            return Err(UpdateError::Archive(format!(
                "refusing non-regular tar entry for '{binary_name}'"
            )));
        }
        return read_bounded(entry, MAX_BINARY_BYTES);
    }
    Err(UpdateError::BinaryNotFound {
        binary: binary_name.to_owned(),
    })
}

/// Verifies `archive_bytes` against `checksum_text` and extracts the executable bytes for `app_name`.
///
/// # Errors
///
/// Returns [`UpdateError`] on missing/mismatched checksum, unsupported archive format,
/// unsafe archive entries, or missing binary.
pub fn verify_and_extract_binary(
    archive_bytes: &[u8],
    asset_name: &str,
    checksum_text: &str,
    app_name: &str,
) -> Result<Vec<u8>, UpdateError> {
    let expected = parse_sha256_sum(checksum_text, asset_name).ok_or_else(|| {
        UpdateError::ChecksumMissing {
            asset: asset_name.to_owned(),
        }
    })?;
    verify_sha256(archive_bytes, &expected)?;
    let lower_name = asset_name.to_ascii_lowercase();
    if Path::new(&lower_name)
        .extension()
        .is_some_and(|ext| ext == "zip")
    {
        let binary_name = format!("{app_name}.exe");
        extract_binary_from_zip(archive_bytes, &binary_name)
    } else if lower_name.ends_with(".tar.xz") {
        extract_binary_from_tar_xz(archive_bytes, app_name)
    } else {
        Err(UpdateError::Archive(format!(
            "unsupported archive format: {asset_name}"
        )))
    }
}

/// Verifies, extracts, stages in the OS temp directory, and atomically replaces the running binary.
///
/// # Errors
///
/// Returns [`UpdateError`] on checksum/extraction failure, temp-file I/O error, or replacement failure.
pub fn install_update_from_bytes(
    archive_bytes: &[u8],
    asset_name: &str,
    checksum_text: &str,
    app_name: &str,
) -> Result<(), UpdateError> {
    let binary_bytes =
        verify_and_extract_binary(archive_bytes, asset_name, checksum_text, app_name)?;
    let tmp_path = write_staged_binary(app_name, &binary_bytes)?;
    let replace_result = self_replace::self_replace(&tmp_path);
    if let Err(err) = fs::remove_file(&tmp_path) {
        warn!(
            filename = %crate::log_filename(&tmp_path),
            error = %err,
            "failed to remove temporary staged update binary"
        );
    }
    replace_result?;
    Ok(())
}

fn write_staged_binary(app_name: &str, bytes: &[u8]) -> Result<PathBuf, UpdateError> {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let filename = format!("{app_name}-update-{}-{seq}{suffix}", std::process::id());
    let path = std::env::temp_dir().join(filename);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o700);
    }
    let mut file = opts.open(&path)?;
    file.write_all(bytes)?;
    Ok(path)
}

fn read_bounded(reader: impl Read, max_bytes: usize) -> Result<Vec<u8>, UpdateError> {
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    let mut limited = reader.take(limit.saturating_add(1));
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|err| UpdateError::Archive(err.to_string()))?;
    if buf.len() > max_bytes {
        return Err(UpdateError::ArchiveTooLarge { max_bytes });
    }
    Ok(buf)
}

fn is_sha256_hex(candidate: &str) -> bool {
    candidate.len() == 64 && candidate.bytes().all(|b| b.is_ascii_hexdigit())
}

fn checksum_filename_matches(entry_name: &str, asset_name: &str) -> bool {
    let cleaned = entry_name.trim_start_matches('*').trim_start_matches("./");
    cleaned == asset_name || cleaned.ends_with(&format!("/{asset_name}"))
}

fn constant_time_eq_bytes(lhs: &[u8], rhs: &[u8]) -> bool {
    if lhs.len() != rhs.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn path_has_unsafe_components(path: &Path) -> bool {
    path.components().any(|comp| {
        matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn matches_target_binary_path(path: &Path, binary_name: &str) -> bool {
    let normal_count = path
        .components()
        .filter(|comp| matches!(comp, Component::Normal(_)))
        .count();
    normal_count <= 2 && path.file_name() == Some(OsStr::new(binary_name))
}
