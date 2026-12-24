//! Locale detection and TOML translation key-parity helpers shared across `kerm` TUIs.

use std::collections::BTreeSet;

/// Supported UI locale identifiers across the `kerm` suite.
pub const SUPPORTED_LOCALES: [&str; 2] = ["en", "fr"];

/// Default fallback locale when the system locale is unavailable or unsupported.
pub const FALLBACK_LOCALE: &str = "en";

/// Normalizes a raw BCP-47 / POSIX locale tag (e.g. `fr-CH`, `fr_FR.UTF-8`) to a supported locale.
#[must_use]
pub fn normalize_locale(raw: &str) -> &'static str {
    let prefix = raw.trim().split(['-', '_', '.']).next().unwrap_or_default();

    SUPPORTED_LOCALES
        .into_iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(prefix))
        .unwrap_or(FALLBACK_LOCALE)
}

/// Resolves the active UI locale from an explicit override or the OS locale (fallback `en`).
#[must_use]
pub fn detect_locale(override_locale: Option<&str>) -> &'static str {
    let detected = override_locale
        .map(str::to_owned)
        .or_else(sys_locale::get_locale);

    detected
        .as_deref()
        .map_or(FALLBACK_LOCALE, normalize_locale)
}

/// Extracts fully-qualified `section.key` names from a TOML translation file for parity tests.
#[must_use]
pub fn extract_toml_keys(source: &str) -> BTreeSet<String> {
    let table = match toml::from_str::<toml::Table>(source) {
        Ok(table) => table,
        Err(err) => {
            tracing::warn!(error = %err, "failed to parse TOML translation keys");
            return BTreeSet::new();
        }
    };
    let mut keys = BTreeSet::new();
    collect_table_keys(&table, "", &mut keys);
    keys
}

/// Returns `key.path: value` entries for TOML string values using French formal register
/// (`vous`, `votre`, `vos`).
///
/// # Errors
///
/// Returns [`toml::de::Error`] if `source` cannot be parsed as a TOML table.
pub fn find_french_formal_register_violations(
    source: &str,
) -> Result<Vec<String>, toml::de::Error> {
    let table: toml::Table = toml::from_str(source)?;
    let mut violations = Vec::new();
    collect_formal_register_violations("", &toml::Value::Table(table), &mut violations);
    Ok(violations)
}

fn collect_formal_register_violations(
    prefix: &str,
    value: &toml::Value,
    violations: &mut Vec<String>,
) {
    match value {
        toml::Value::Table(table) => {
            for (key, nested) in table {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                collect_formal_register_violations(&path, nested, violations);
            }
        }
        toml::Value::String(text) => {
            let has_formal = text
                .split(|ch: char| !ch.is_alphabetic())
                .any(|word| matches!(word.to_lowercase().as_str(), "vous" | "votre" | "vos"));
            if has_formal {
                violations.push(format!("{prefix}: {text}"));
            }
        }
        _ => {}
    }
}

fn collect_table_keys(table: &toml::Table, prefix: &str, keys: &mut BTreeSet<String>) {
    for (key, value) in table {
        let full_key = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        if let Some(nested) = value.as_table() {
            collect_table_keys(nested, &full_key, keys);
        } else {
            keys.insert(full_key);
        }
    }
}

/// RAII guard for serializing and restoring global locale state in tests.
#[derive(Debug)]
pub struct LocaleGuard {
    prev: String,
    restore: fn(&str),
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl LocaleGuard {
    /// Acquires a process-wide mutex, records the current locale via `current`, applies `locale`
    /// via `apply`, and restores the previous locale when dropped.
    pub fn set(locale: &str, current: fn() -> String, apply: fn(&str)) -> Self {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let lock = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev = current();
        apply(locale);
        Self {
            prev,
            restore: apply,
            _lock: lock,
        }
    }
}

impl Drop for LocaleGuard {
    fn drop(&mut self) {
        (self.restore)(&self.prev);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FALLBACK_LOCALE, extract_toml_keys, find_french_formal_register_violations,
        normalize_locale,
    };

    #[test]
    fn normalizes_supported_bcp47_and_posix_tags() {
        assert_eq!(normalize_locale("fr"), "fr");
        assert_eq!(normalize_locale("fr-CH"), "fr");
        assert_eq!(normalize_locale("fr_FR.UTF-8"), "fr");
        assert_eq!(normalize_locale("EN-us"), "en");
        assert_eq!(normalize_locale("de-CH"), FALLBACK_LOCALE);
        assert_eq!(normalize_locale(""), FALLBACK_LOCALE);
    }

    #[test]
    fn extracts_section_qualified_toml_keys() {
        let keys =
            extract_toml_keys("[app]\nname = \"kerm\"\n# comment\n[help]\ntitle = \"Help\"\n");
        assert!(keys.contains("app.name"));
        assert!(keys.contains("help.title"));
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn handles_inline_section_comments_and_multiline_strings_with_equals() {
        let raw = r#"
top = "root"

[section] # inline comment
desc = """
line one
fake_key = not a key
"""

[nested.sub] # another comment
value = "ok"
"#;
        let keys = extract_toml_keys(raw);
        assert!(keys.contains("top"));
        assert!(keys.contains("section.desc"));
        assert!(keys.contains("nested.sub.value"));
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn returns_empty_set_on_invalid_toml() {
        assert!(extract_toml_keys("[broken\nkey = ").is_empty());
    }

    #[test]
    fn finds_french_formal_register_violations() -> Result<(), toml::de::Error> {
        let raw = r#"
[room]
ok = "Entre un nom de salle (toi)"
formal_pronoun = "(vous)"
formal_possessive = "Votre micro est coupé"
formal_plural = "Vos paramètres"
"#;
        let violations = find_french_formal_register_violations(raw)?;
        assert_eq!(violations.len(), 3);
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with("room.formal_pronoun:"))
        );
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with("room.formal_possessive:"))
        );
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with("room.formal_plural:"))
        );
        assert!(find_french_formal_register_violations("[broken\nkey = ").is_err());
        Ok(())
    }
}
