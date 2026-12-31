//! Shared TUI primitives and single-responsibility UI components for `kerm`.
//!
//! Strictly locale-agnostic: each binary crate owns its own `locales/{en,fr}.toml` translations.

pub mod cli;
pub mod clipboard;
pub mod completion;
pub mod components;
pub mod config;
pub mod emoji;
/// Canonical terminal input, stream, and theme event types re-exported from [`termina`].
pub mod event {
    pub use termina::{
        Event, EventReader, EventStream, WindowSize,
        event::{
            KeyCode, KeyEvent, KeyEventKind, KeyEventState, MediaKeyCode, ModifierKeyCode,
            Modifiers, MouseButton, MouseEvent, MouseEventKind,
        },
    };
}
pub mod graphics;
pub mod hyperlinks;
pub mod keymap;
pub mod markdown;
pub mod notify;
pub mod terminal;
pub mod text;
pub mod text_highlight;
pub mod text_scroll;
pub mod text_wrap;
pub mod theme;

pub use cli::{CommonCliArgs, save_if_overridden};
pub use clipboard::{
    ClipboardEnvironment, ClipboardRoute, copy_to_clipboard, copy_to_clipboard_with,
    encode_osc52_sequence, write_os_clipboard, write_osc52_clipboard,
};
pub use completion::{
    CommandDef, CompletionVisibility, InlineCycleState, InlineToken, InlineTriggerKind,
    MIN_EMOJI_QUERY_LEN, SlashCompletion, SlashInput, active_inline_token,
    apply_inline_tab_completion, complete_command_names, complete_from_list, complete_keymap_arg,
    complete_theme_arg, complete_theme_names, complete_update_arg, detect_inline_token,
    dispatch_slash_completion, ghost_suffix, next_completion, parse_slash_input, prev_completion,
    replace_inline_token,
};
pub use components::{
    brand::{
        BRAND_GLYPH_HEIGHT, BRAND_GLYPH_WIDTH, BRAND_PANEL_HEIGHT, BrandIcon, brand_glyph_lines,
        render_brand_card_header, render_brand_panel, split_brand_card,
    },
    completion::{
        ActiveGhost, accept_ghost_completion, active_ghost_completion, render_completion_slot,
        render_ghost_text, render_inline_completion_strip,
    },
    composer::{
        ComposerContext, ComposerPos, ComposerStyle, apply_composer_fallback_key,
        apply_composer_key, apply_composer_paste, apply_line_key, apply_line_paste,
        composer_height, configure_composer_textarea, handle_composer_tab_key,
        new_composer_textarea, render_open_composer, replace_composer_text,
        replace_composer_text_with_cursor_and_selection, set_composer_cursor,
        step_composer_history,
    },
    dividers::{
        STATIC_SPINNER_GLYPH, SpinnerFrame, render_centered_spinner, render_composer_rule,
        render_header_rule, render_horizontal_divider, render_horizontal_divider_with_right_label,
        render_input_divider, render_modal_divider, render_vertical_divider, spinner_glyph,
    },
    help_bar::{
        build_help_bar_line, build_responsive_help_bar, modal_cancel_key, modal_confirm_key,
        modal_filter_lr_key, modal_filterable_cancel_key, modal_filterable_confirm_key,
        modal_filterable_filter_lr_key, modal_filterable_nav_ud_key, modal_focus_next_key,
        modal_footer_esc_rect, modal_footer_key_rect, modal_nav_lr_key, modal_nav_ud_key,
        modal_picker_nav_key, pair_key,
    },
    help_modal::{
        HelpModalLabels, HelpModalLayout, HelpModalOutcome, HelpSection, handle_help_modal_key,
        render_help_modal, scroll_help_modal,
    },
    input_box::{InputBoxProps, render_input_box},
    keymap_picker::{
        KeymapPickerLabels, KeymapPickerLayout, KeymapPickerOutcome, KeymapPickerState,
        render_keymap_picker_modal, render_keymap_picker_modal_with,
    },
    list::{
        ListPickerAction, NamedPickerRegistry, NamedPickerState, clamp_index,
        handle_filterable_picker_key, handle_list_picker_key, hit_list_row, is_bare_printable_char,
        list_window, wrap_index,
    },
    modal::{
        ModalFrame, ModalFrameSpec, centered_rect, clear_overlay_rect, render_modal_frame,
        render_modal_frame_with_padding,
    },
    notify_settings::{
        NotifySettingsLabels, NotifySettingsLayout, NotifySettingsOutcome, NotifySettingsState,
        NotifySettingsValues, apply_notify_settings_item, format_notify_backend,
        handle_notify_settings_key, notify_item_at_row, render_notify_settings_modal,
        render_notify_settings_modal_with,
    },
    shell::{
        MIN_TERMINAL_HEIGHT, MIN_TERMINAL_WIDTH, ShellLayout, header_height, prepare_pane_header,
        render_app_shell, render_brand_header, render_brand_header_with_subtitle_style,
        render_too_small,
    },
    theme_picker::{
        ThemePickerLabels, ThemePickerLayout, ThemePickerOutcome, ThemePickerState,
        render_theme_picker_modal, render_theme_picker_modal_with,
    },
    toast::{BannerKind, render_banner_toast},
    update_modal::{
        UpdateModalLabels, UpdateModalLayout, UpdateModalOutcome, UpdateModalPhase,
        UpdateModalState, UpdateOverlayRef, WhatsNewModalLabels, WhatsNewModalOutcome,
        WhatsNewModalState, apply_update_event, begin_update_modal_install, format_update_badge,
        handle_update_modal_key, handle_whats_new_modal_key, render_markdown_body,
        render_update_modal, render_update_modal_with, render_update_overlay_with,
        render_whats_new_modal, render_whats_new_modal_with,
    },
};
pub use config::{
    SECTION_TUI, TuiConfig, TuiConfigStore, TuiPreferences, apply_common_cli_overrides,
    apply_persisted_preference, keymaps_dir,
};
pub use emoji::{
    format_inline_text, format_multiline_text, replace_shortcodes, resolve_shortcode_glyph,
};
pub use fuzzy::{FuzzyMatcher, FuzzyQuery};
pub use graphics::{
    EncodedHdImage, GraphicsProtocol, RgbaFrame, clear_hd_graphics, clear_hd_on_deactivate,
    clear_hd_sequence, encode_hd_image, render_frame_halfblocks, render_halfblocks_centered,
    write_hd_image,
};
pub use history::InputHistory;
pub use hyperlinks::{
    HyperlinkRegion, detect_osc8_support, supports_osc8_hyperlinks, write_osc8_overlays,
};
pub use i18n::{
    FALLBACK_LOCALE, LocaleGuard, SUPPORTED_LOCALES, detect_locale, extract_toml_keys,
    find_french_formal_register_violations, normalize_locale,
};
pub use kerm_app::{
    UiConfigStore, UiPreferences, brand, fuzzy, history, i18n, logging, markdown_scan, motion, os,
    prefs, presets, update, url,
};
pub use keymap::{
    ChordEventExt, ChordState, CommonComposerAction, CommonGlobalAction, CommonKeymap,
    CommonKeymapEventExt, CommonModalAction, CommonNavAction, DispatchOutcome, Key, KeyInput,
    KeyMods, KeySeq, KeySpec, Keymap, KeymapBanner, KeymapCommandArg, KeymapEntry, KeymapFile,
    KeymapFileOutcome, KeymapPreset, KeymapRegistry, KeymapScaffoldEntry, KeymapScaffoldSection,
    KeymapTargetError, LayerMatch, ParseKeyError, ScaffoldAction, TwoLayerAction,
    apply_keymap_file_outcome, build_scaffold_section, common_scaffold_sections,
    create_and_open_keymap_file, create_keymap_file, define_scaffold_sections, format_key_input,
    format_key_input_toml, format_key_inputs, format_key_seq, format_key_seq_toml,
    key_event_to_input, normalize_custom_keymap_name, open_existing_keymap_file, parse_key_seq,
    parse_keymap_command_arg, render_keymap_scaffold, resolve_keymap_custom_target,
    update_keymap_file,
};
pub use markdown::{
    LinkedSpan, MarkdownLine, MarkdownLineKind, MarkdownOptions, highlight_code_lines,
    render_markdown, render_markdown_with_links, render_markdown_with_options,
};
pub use motion::{reduced_motion, resolve_reduced_motion};
pub use notify::{
    BEL, NotifyCapabilities, NotifyTerminalHint, NotifyTransport, apply_window_title,
    dispatch_notification, encode_osc0_title, encode_osc9, encode_osc99, encode_osc777,
    reset_window_title, reset_window_title_if_modified, ring_bell, send_desktop_notification,
    set_window_title, wrap_tmux_passthrough,
};
pub use os::{open_file_in_os, open_target_in_os};
pub use terminal::{
    AppTerminal, BorderCell, FrameFixes, LineTail, MAX_COALESCE_POLLS, MAX_WHEEL_STEPS_PER_FRAME,
    ProgressGuard, ProgressTracker, RectRowClear, SplitRowReanchor, TerminalCapabilities,
    TerminalEvent, TerminalOptions, TerminalProgress, TerminalSession, UI_TICK_INTERVAL,
    collect_rect_interior_clears, collect_rect_line_tails, collect_split_reanchors,
    drain_wheel_burst, encode_osc9_progress, encode_osc11_background, flush_interior_clears,
    flush_line_tails, flush_split_reanchors, map_terminal_event, normalize_altgr_key,
    poll_ready_terminal_event, reset_terminal_background_if_modified,
    reset_terminal_progress_if_active, set_terminal_progress, sync_terminal_background,
    wheel_scroll_direction,
};
pub use text::{
    current_unix_ms, format_date, format_hhmm, init_local_offset, local_today,
    local_utc_offset_seconds, sanitize_display_multiline_text, sanitize_display_text,
    sanitize_multiline_text, sanitize_pasted_text, sanitize_terminal_text, shorten_path_display,
    shorten_url_display, strip_http_scheme, tail_to_width, truncate_middle, truncate_to_width,
    with_timezone_override,
};
pub use text_highlight::{find_highlight_ranges, highlight_spans};
pub use text_scroll::{
    linked_spans_width, render_inline_hscrollbar, slice_linked_spans_horizontal,
    slice_styled_spans_horizontal,
};
pub use text_wrap::{
    WrappedLinkedRow, WrappedRow, wrap_linked_spans_detailed, wrap_styled_spans,
    wrap_styled_spans_detailed,
};
pub use theme::{
    AUTO_THEME_NAME, AutoThemeArg, ColorScheme, NamedColor, PaletteEntry, PaletteRegistry, Rgb,
    Theme, ThemeColor, ThemeCommandArg, ThemeEditTargetError, ThemeEntry, ThemeFileOutcome,
    ThemePalette, ThemePreset, ThemeRegistry, clear_surface_rect, create_and_open_theme_file,
    create_theme_file, dim_backdrop, fill_surface, input_accent_bar, normalize_custom_theme_name,
    open_existing_theme_file, parse_theme_command_arg, resolve_existing_theme_file,
    resolve_theme_edit_target, theme_file_outcome_banner_parts,
};
pub use update::{format_cli_update_line, run_cli_update_printed};
