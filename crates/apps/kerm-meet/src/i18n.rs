//! Locale initialization and translation key-parity tests for `kerm-meet`.

/// Initializes `rust_i18n` from an explicit override or the OS locale.
pub(crate) fn init(override_locale: Option<&str>) -> &'static str {
    let locale = kerm_tui::detect_locale(override_locale);
    rust_i18n::set_locale(locale);
    locale
}

#[cfg(test)]
pub(crate) struct TestLocaleGuard;

#[cfg(test)]
impl TestLocaleGuard {
    pub(crate) fn set(locale: &str) -> kerm_tui::LocaleGuard {
        kerm_tui::LocaleGuard::set(
            locale,
            || rust_i18n::locale().to_string(),
            rust_i18n::set_locale,
        )
    }
}

#[cfg(test)]
mod tests {
    use kerm_tui::{extract_toml_keys, find_french_formal_register_violations};

    use super::{TestLocaleGuard, init};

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

    #[test]
    fn french_locale_uses_informal_register_consistently() -> Result<(), toml::de::Error> {
        let violations =
            find_french_formal_register_violations(include_str!("../locales/fr.toml"))?;
        assert!(
            violations.is_empty(),
            "fr.toml must consistently use informal 'tu' register, found formal phrasing in: {violations:?}"
        );
        Ok(())
    }

    #[test]
    fn init_resolves_english_and_french_strings() {
        let _guard = TestLocaleGuard::set("en");

        assert_eq!(init(Some("en-US")), "en");
        assert_eq!(
            rust_i18n::t!("lobby.title").as_ref(),
            "Join or create a room"
        );
        assert_eq!(rust_i18n::t!("room.you_tag").as_ref(), "(you)");

        assert_eq!(init(Some("fr-CH")), "fr");
        assert_eq!(
            rust_i18n::t!("lobby.title").as_ref(),
            "Rejoindre ou créer une salle"
        );
        assert_eq!(rust_i18n::t!("room.you_tag").as_ref(), "(toi)");

        assert_eq!(init(Some("de-DE")), "en");
        assert_eq!(
            rust_i18n::t!("lobby.title").as_ref(),
            "Join or create a room"
        );
    }
}
