//! Locale detection and initialization for the `kirck` TUI.

/// Supported UI locale identifiers.
const SUPPORTED_LOCALES: [&str; 2] = ["en", "fr"];

/// Default fallback locale when the system locale is unavailable or unsupported.
const FALLBACK_LOCALE: &str = "en";

/// Normalizes a raw BCP-47 / POSIX locale tag (e.g. `fr-CH`, `fr_FR.UTF-8`) to a supported locale.
#[must_use]
fn normalize_locale(raw: &str) -> &'static str {
    let prefix = raw.trim().split(['-', '_', '.']).next().unwrap_or_default();

    SUPPORTED_LOCALES
        .into_iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(prefix))
        .unwrap_or(FALLBACK_LOCALE)
}

/// Initializes `rust_i18n` from an explicit override or the OS locale.
pub(crate) fn init(override_locale: Option<&str>) -> &'static str {
    let detected = override_locale
        .map(str::to_owned)
        .or_else(sys_locale::get_locale);

    let locale = detected
        .as_deref()
        .map_or(FALLBACK_LOCALE, normalize_locale);

    rust_i18n::set_locale(locale);
    locale
}

#[cfg(test)]
pub(crate) struct TestLocaleGuard {
    prev: String,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl TestLocaleGuard {
    pub(crate) fn set(locale: &str) -> Self {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let lock = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev = rust_i18n::locale().to_string();
        rust_i18n::set_locale(locale);
        Self { prev, _lock: lock }
    }
}

#[cfg(test)]
impl Drop for TestLocaleGuard {
    fn drop(&mut self) {
        rust_i18n::set_locale(&self.prev);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{FALLBACK_LOCALE, normalize_locale};

    fn extract_toml_keys(source: &str) -> BTreeSet<String> {
        let mut section = String::new();
        let mut keys = BTreeSet::new();

        for raw_line in source.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = header.trim().to_owned();
                continue;
            }
            if let Some((key, _)) = line.split_once('=') {
                let key = key.trim();
                if key == "_version" {
                    continue;
                }
                let full_key = if section.is_empty() {
                    key.to_owned()
                } else {
                    format!("{section}.{key}")
                };
                keys.insert(full_key);
            }
        }

        keys
    }

    #[test]
    fn normalizes_bcp47_and_posix_tags() {
        assert_eq!(normalize_locale("fr-CH"), "fr");
        assert_eq!(normalize_locale("fr_FR.UTF-8"), "fr");
        assert_eq!(normalize_locale("EN-us"), "en");
        assert_eq!(normalize_locale("de-CH"), FALLBACK_LOCALE);
        assert_eq!(normalize_locale(""), FALLBACK_LOCALE);
    }

    #[test]
    fn en_and_fr_locale_files_have_identical_keys() {
        let en = extract_toml_keys(include_str!("../locales/en.toml"));
        let fr = extract_toml_keys(include_str!("../locales/fr.toml"));

        assert!(!en.is_empty(), "en.toml must contain translation keys");
        assert_eq!(en, fr, "en.toml and fr.toml keys must stay in sync");
    }

    #[test]
    fn resolves_real_translations_for_en_and_fr() {
        let en_msg = rust_i18n::t!("app.missing_token", locale = "en");
        let fr_msg = rust_i18n::t!("app.missing_token", locale = "fr");

        assert_ne!(en_msg, "app.missing_token");
        assert_ne!(fr_msg, "app.missing_token");
        assert!(en_msg.contains("IK_API_TOKEN"));
        assert!(fr_msg.contains("IK_API_TOKEN"));
    }
}
