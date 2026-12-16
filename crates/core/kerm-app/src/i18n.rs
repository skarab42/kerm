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

#[cfg(test)]
mod tests {
    use super::{FALLBACK_LOCALE, extract_toml_keys, normalize_locale};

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
}
