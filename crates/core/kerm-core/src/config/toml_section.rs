//! Section-scoped TOML deserialization, replacement, and recursive merge helpers.

use serde::{Serialize, de::DeserializeOwned};
use tracing::warn;

use crate::CoreError;

/// Deserializes `[section]` from a TOML table, logging a warning and falling back to
/// [`Default::default`] if the section is absent or malformed.
#[must_use]
pub fn parse_toml_section<T: DeserializeOwned + Default>(table: &toml::Table, section: &str) -> T {
    let Some(value) = table.get(section).cloned() else {
        return T::default();
    };
    match value.try_into() {
        Ok(parsed) => parsed,
        Err(err) => {
            warn!(
                section,
                error = %err,
                "invalid config.toml section; using defaults"
            );
            T::default()
        }
    }
}

/// Serializes `value` and writes it into `[section]` of `table`, leaving unrelated sections intact.
///
/// # Errors
///
/// Returns [`CoreError::TomlSerialize`] if `value` cannot be converted into a TOML value.
pub fn write_toml_section<T: Serialize>(
    table: &mut toml::Table,
    section: &str,
    value: &T,
) -> Result<(), CoreError> {
    table.insert(section.to_owned(), toml::Value::try_from(value)?);
    Ok(())
}

/// Serializes `value` as a TOML table and merges its entries into `[section]` of `table`,
/// preserving any existing unknown keys or sub-tables within `[section]` as well as all
/// unrelated sections.
///
/// Nested tables present in both the existing section and `value` are merged recursively.
///
/// # Errors
///
/// Returns [`CoreError::TomlSerialize`] if `value` cannot be converted into a TOML value.
pub fn merge_toml_section<T: Serialize>(
    table: &mut toml::Table,
    section: &str,
    value: &T,
) -> Result<(), CoreError> {
    let serialized = toml::Value::try_from(value)?;
    match (table.get_mut(section), serialized) {
        (Some(toml::Value::Table(existing)), toml::Value::Table(incoming)) => {
            merge_toml_tables(existing, incoming);
        }
        (_, other) => {
            table.insert(section.to_owned(), other);
        }
    }
    Ok(())
}

fn merge_toml_tables(existing: &mut toml::Table, incoming: toml::Table) {
    for (key, val) in incoming {
        match (existing.get_mut(&key), val) {
            (Some(toml::Value::Table(existing_sub)), toml::Value::Table(incoming_sub)) => {
                merge_toml_tables(existing_sub, incoming_sub);
            }
            (_, new_val) => {
                existing.insert(key, new_val);
            }
        }
    }
}

/// Replaces or removes `[section.subsection]` inside `table` while preserving all sibling
/// keys in `[section]` (including unknown keys) and all unrelated top-level sections.
///
/// Passing `None` removes `subsection` from `[section]` (and removes `[section]` if empty).
///
/// # Errors
///
/// Returns [`CoreError::TomlSerialize`] if `value` cannot be converted into a TOML value.
pub fn replace_toml_subsection<T: Serialize>(
    table: &mut toml::Table,
    section: &str,
    subsection: &str,
    value: Option<&T>,
) -> Result<(), CoreError> {
    let Some(value) = value else {
        if let Some(toml::Value::Table(parent)) = table.get_mut(section) {
            parent.remove(subsection);
            if parent.is_empty() {
                table.remove(section);
            }
        }
        return Ok(());
    };

    let serialized = toml::Value::try_from(value)?;
    let entry = table
        .entry(section.to_owned())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::Table::new());
    }
    if let toml::Value::Table(parent) = entry {
        parent.insert(subsection.to_owned(), serialized);
    }
    Ok(())
}
