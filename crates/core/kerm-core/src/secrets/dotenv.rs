//! `.env` file parsing, serialization, lookup, and key cleanup helpers.

use std::{collections::BTreeMap, fs, io, path::Path};

use tracing::warn;

use super::{ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY};
use crate::{
    BearerToken, CoreError, KermPaths,
    fs_security::{restrict_dir_permissions, write_secret_file},
};

fn is_simple_bare_dotenv_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '#' | '\'' | '"' | '\\' | '$'))
}

fn push_dotenv_value(out: &mut String, value: &str) {
    if is_simple_bare_dotenv_value(value) {
        out.push_str(value);
        return;
    }

    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

pub(super) fn write_dotenv_map(
    env_path: &Path,
    entries: &BTreeMap<String, String>,
) -> Result<(), CoreError> {
    let mut content = String::new();
    for (key, value) in entries {
        content.push_str(key);
        content.push('=');
        push_dotenv_value(&mut content, value);
        content.push('\n');
    }
    write_secret_file(env_path, &content)?;
    Ok(())
}

pub(super) fn lookup_dotenv_with_warn(path: &Path, svc_key: &str) -> Option<String> {
    match read_dotenv_map(path) {
        Ok(map) => lookup_precedence(&map, svc_key),
        Err(err) => {
            warn!(
                filename = %crate::log_filename(path),
                error = %err,
                "failed to read .env file while resolving token"
            );
            None
        }
    }
}

fn map_dotenv_error(err: dotenvy::Error) -> CoreError {
    match err {
        dotenvy::Error::Io(io_err) => CoreError::Io(io_err),
        dotenvy::Error::LineParse(_, column) => CoreError::DotenvParse { column },
        _ => CoreError::DotenvParse { column: 0 },
    }
}

pub(super) fn read_dotenv_map(path: &Path) -> Result<BTreeMap<String, String>, CoreError> {
    let iter = match dotenvy::from_path_iter(path) {
        Ok(iter) => iter,
        Err(dotenvy::Error::Io(io_err)) if io_err.kind() == io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(err) => return Err(map_dotenv_error(err)),
    };
    let mut map = BTreeMap::new();
    for item in iter {
        let (key, value) = item.map_err(map_dotenv_error)?;
        map.insert(key, value);
    }
    Ok(map)
}

pub(super) fn lookup_precedence(map: &BTreeMap<String, String>, svc_key: &str) -> Option<String> {
    [svc_key, ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY]
        .into_iter()
        .find_map(|key| {
            map.get(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
}

/// Removes `keys` from `env_path`, deleting the file when no entries remain.
///
/// Returns `Ok(true)` if at least one key was removed, or `Ok(false)` when the file
/// does not exist or none of `keys` were present.
pub(super) fn remove_dotenv_keys(env_path: &Path, keys: &[&str]) -> Result<bool, CoreError> {
    if !env_path.exists() {
        return Ok(false);
    }
    let mut entries = read_dotenv_map(env_path)?;
    let mut removed = false;
    for key in keys {
        if entries.remove(*key).is_some() {
            removed = true;
        }
    }
    if !removed {
        return Ok(false);
    }
    if entries.is_empty() {
        remove_file_if_exists(env_path)?;
    } else {
        write_dotenv_map(env_path, &entries)?;
    }
    Ok(true)
}

pub(super) fn save_dotenv_token(
    paths: &KermPaths,
    token: &BearerToken,
    resolve_key: impl FnOnce(&BTreeMap<String, String>) -> String,
) -> Result<(), CoreError> {
    if !paths.allow_secret_persistence() {
        return Err(CoreError::SecretPersistenceRefused);
    }

    fs::create_dir_all(paths.config_dir())?;
    restrict_dir_permissions(paths.config_dir())?;

    let env_path = paths.env_path();
    let mut entries = read_dotenv_map(&env_path)?;
    let key = resolve_key(&entries);
    entries.insert(key, token.expose_secret().to_owned());

    write_dotenv_map(&env_path, &entries)
}

fn remove_file_if_exists(path: &Path) -> Result<(), CoreError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(CoreError::Io(err)),
    }
}
