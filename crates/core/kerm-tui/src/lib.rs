//! Shared Charm-inspired TUI primitives for the `kerm` suite.
//!
//! Strictly locale-agnostic: each binary crate owns its own `locales/{en,fr}.toml` translations.

pub mod i18n;
pub mod logging;
pub mod terminal;
pub mod theme;

pub use i18n::{
    FALLBACK_LOCALE, SUPPORTED_LOCALES, detect_locale, extract_toml_keys, normalize_locale,
};
pub use terminal::{
    SplitRowReanchor, TerminalSession, collect_rect_line_tails, collect_split_reanchors,
    flush_line_tails, flush_split_reanchors, normalize_altgr_key,
};
pub use theme::{Theme, ThemePreset};
