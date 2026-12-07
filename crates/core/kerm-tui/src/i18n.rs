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
    let mut section = String::new();
    let mut keys = BTreeSet::new();

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            header.trim().clone_into(&mut section);
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                if section.is_empty() {
                    keys.insert(key.to_owned());
                } else {
                    keys.insert(format!("{section}.{key}"));
                }
            }
        }
    }

    keys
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
}
