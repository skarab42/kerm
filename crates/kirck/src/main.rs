//! `kirck` — terminal user interface for Infomaniak kChat.

mod i18n;

use color_eyre::Result;

rust_i18n::i18n!("locales", fallback = "en");

fn main() -> Result<()> {
    color_eyre::install()?;
    let _locale = i18n::init(None);
    Ok(())
}
