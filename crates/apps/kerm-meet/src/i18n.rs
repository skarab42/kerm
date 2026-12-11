//! Locale initialization and translation key-parity tests for `kerm-meet`.

/// Initializes `rust_i18n` from an explicit override or the OS locale.
pub(crate) fn init(override_locale: Option<&str>) -> &'static str {
    let locale = kerm_tui::detect_locale(override_locale);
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
    use kerm_tui::extract_toml_keys;

    #[test]
    fn locale_files_have_exact_key_parity() {
        let en = extract_toml_keys(include_str!("../locales/en.toml"));
        let fr = extract_toml_keys(include_str!("../locales/fr.toml"));

        let missing_in_fr: Vec<&String> = en.difference(&fr).collect();
        let missing_in_en: Vec<&String> = fr.difference(&en).collect();

        assert!(
            missing_in_fr.is_empty() && missing_in_en.is_empty(),
            "locale key mismatch: missing_in_fr={missing_in_fr:?}, missing_in_en={missing_in_en:?}"
        );
        assert!(!en.is_empty(), "locale files must not be empty");
    }
}
