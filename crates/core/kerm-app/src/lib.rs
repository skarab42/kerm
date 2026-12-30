//! UI-agnostic application utilities shared across `kerm` applications.
//!
//! Strictly locale-agnostic and free of CLI (`clap`) and terminal (`ratatui`/`termina`)
//! dependencies.

pub mod brand;
pub mod clipboard;
pub mod completion;
pub mod custom_file;
pub mod emoji;
pub mod fuzzy;
pub mod history;
pub mod i18n;
pub mod keymap;
pub mod logging;
pub mod markdown_scan;
pub mod media;
pub mod motion;
pub mod notify;
pub mod os;
pub mod prefs;
pub mod presets;
pub mod text;
pub mod text_highlight;
pub mod theme;
pub mod update;
pub mod url;

pub use brand::BrandIcon;
pub use clipboard::write_os_clipboard;
pub use completion::{
    CommandDef, CompletionVisibility, InlineCycleState, InlineToken, InlineTriggerKind,
    MIN_EMOJI_QUERY_LEN, SlashCompletion, SlashInput, char_col_to_byte, complete_command_names,
    complete_from_list, complete_named_subcommands, complete_theme_names, complete_update_arg,
    detect_inline_token, dispatch_slash_completion, ghost_suffix, next_completion,
    parse_slash_input, prev_completion,
};
pub use emoji::{
    EmojiSearchRank, compare_emoji_rank, format_inline_text, format_multiline_text,
    match_standard_emoji, replace_shortcodes, resolve_shortcode_glyph,
};
pub use fuzzy::{FuzzyMatcher, FuzzyQuery, normalize_char};
pub use history::InputHistory;
pub use i18n::{
    FALLBACK_LOCALE, LocaleGuard, SUPPORTED_LOCALES, detect_locale, extract_toml_keys,
    find_french_formal_register_violations, normalize_locale,
};
pub use keymap::{
    ChordState, CommonComposerAction, CommonGlobalAction, CommonKeymap, CommonModalAction,
    CommonNavAction, DispatchOutcome, Key, KeyInput, KeyMods, KeySeq, KeySpec, Keymap,
    KeymapBanner, KeymapCommandArg, KeymapEntry, KeymapFile, KeymapFileOutcome, KeymapPreset,
    KeymapRegistry, KeymapScaffoldEntry, KeymapScaffoldSection, KeymapTargetError, LayerMatch,
    ParseKeyError, ScaffoldAction, TwoLayerAction, apply_keymap_file_outcome,
    build_scaffold_section, common_scaffold_sections, create_and_open_keymap_file,
    create_keymap_file, format_key_input, format_key_input_toml, format_key_inputs, format_key_seq,
    format_key_seq_toml, normalize_custom_keymap_name, open_existing_keymap_file, parse_key_seq,
    parse_keymap_command_arg, render_keymap_scaffold, resolve_keymap_custom_target,
    update_keymap_file,
};
pub use markdown_scan::{ChatTokenKind, ChatTokenMatch, find_chat_tokens};
pub use media::RgbaFrame;
pub use motion::{reduced_motion, resolve_reduced_motion};
pub use notify::{
    MAX_NOTIFY_BODY_CHARS, MAX_NOTIFY_TITLE_CHARS, sanitize_notification_field,
    sanitize_notification_payload, send_native_os_notification,
    send_native_os_notification_blocking,
};
pub use os::{open_file_in_os, open_target_in_os};
pub use prefs::{UiConfigStore, UiPreferences};
pub use presets::{ThemePreset, clamp_index, join_preset_names, parse_preset_name, wrap_index};
pub use text::{
    current_unix_ms, format_date, format_hhmm, init_local_offset, local_today,
    local_utc_offset_seconds, replace_home_prefix, sanitize_display_multiline_text,
    sanitize_display_text, sanitize_pasted_text, shorten_path_display, strip_http_scheme,
    with_timezone_override,
};
pub use text_highlight::find_highlight_ranges;
pub use theme::{
    AUTO_THEME_NAME, AutoThemeArg, ColorScheme, NamedColor, PaletteEntry, PaletteRegistry,
    ParseThemeColorError, Rgb, ThemeColor, ThemeCommandArg, ThemeEditTargetError, ThemeFileOutcome,
    ThemePalette, create_and_open_theme_file, create_theme_file, format_color_toml,
    nick_color_index, normalize_custom_theme_name, open_existing_theme_file, parse_color,
    parse_theme_command_arg, resolve_existing_theme_file, resolve_theme_edit_target,
};
pub use update::{
    UpdatePhase, apply_update_check_outcome, apply_update_event, apply_update_install_outcome,
    format_cli_update_line, format_update_badge, run_cli_update_printed,
};
pub use url::{find_any_url_ranges, find_http_urls, first_http_url, is_http_url};
