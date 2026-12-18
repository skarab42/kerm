//! UI-agnostic application utilities shared across `kerm` applications.
//!
//! Strictly locale-agnostic and free of terminal (`ratatui`/`crossterm`) dependencies.

pub mod cli;
pub mod clipboard;
pub mod completion;
pub mod emoji;
pub mod fuzzy;
pub mod history;
pub mod i18n;
pub mod logging;
pub mod markdown_scan;
pub mod media;
pub mod notify;
pub mod os;
pub mod presets;
pub mod text;
pub mod url;

pub use cli::{CommonCliArgs, UiConfigStore, UiPreferences};
pub use clipboard::write_os_clipboard;
pub use completion::{
    CommandDef, CompletionVisibility, InlineCycleState, InlineToken, InlineTriggerKind,
    MIN_EMOJI_QUERY_LEN, SlashCompletion, SlashInput, char_col_to_byte, complete_command_names,
    complete_from_list, complete_keymap_names, complete_theme_names, complete_update_arg,
    detect_inline_token, dispatch_slash_completion, ghost_suffix, next_completion,
    parse_slash_input, prev_completion,
};
pub use emoji::{
    format_inline_text, format_multiline_text, replace_shortcodes, resolve_shortcode_glyph,
};
pub use fuzzy::{FuzzyMatcher, FuzzyQuery};
pub use history::InputHistory;
pub use i18n::{
    FALLBACK_LOCALE, LocaleGuard, SUPPORTED_LOCALES, detect_locale, extract_toml_keys,
    normalize_locale,
};
pub use media::RgbaFrame;
pub use notify::send_native_os_notification;
pub use os::{open_file_in_os, open_target_in_os};
pub use presets::{KeymapPreset, ThemePreset, join_preset_names, parse_preset_name, wrap_index};
pub use text::{
    format_date, format_hhmm, init_local_offset, sanitize_multiline_text, sanitize_pasted_text,
    sanitize_terminal_text, with_timezone_override,
};
pub use url::{find_any_url_ranges, find_http_urls, first_http_url, is_http_url};
