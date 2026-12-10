//! Shared TUI primitives and single-responsibility UI components for `kerm`.
//!
//! Strictly locale-agnostic: each binary crate owns its own `locales/{en,fr}.toml` translations.

pub mod completion;
pub mod components;
pub mod graphics;
pub mod history;
pub mod i18n;
pub mod logging;
pub mod terminal;
pub mod text;
pub mod theme;

pub use completion::{
    CommandDef, CompletionVisibility, SlashCompletion, complete_command_names, complete_from_list,
    fuzzy_rank, ghost_suffix, next_completion, prev_completion,
};
pub use components::{
    brand::{
        BRAND_GLYPH_HEIGHT, BRAND_GLYPH_WIDTH, BRAND_PANEL_HEIGHT, BrandIcon, brand_glyph_lines,
        render_brand_card_header, render_brand_panel, split_brand_card,
    },
    completion::{render_completion_strip, render_ghost_text},
    composer::{apply_composer_key, apply_line_key, delete_prev_word, render_open_composer},
    dividers::{render_horizontal_divider, render_vertical_divider, spinner_glyph},
    help_bar::{build_help_bar_line, build_responsive_help_bar, modal_footer_esc_rect},
    help_modal::{HelpModalLabels, HelpModalLayout, HelpSection, render_help_modal},
    input_box::{InputBoxProps, render_input_box},
    modal::{ModalFrame, centered_rect, render_modal_frame},
    shell::{
        MIN_TERMINAL_HEIGHT, MIN_TERMINAL_WIDTH, ShellLayout, render_app_shell,
        render_brand_header, render_too_small,
    },
    theme_picker::{
        ThemePickerLabels, ThemePickerLayout, ThemePickerOutcome, ThemePickerState,
        render_theme_picker_modal, theme_picker_row_line,
    },
    toast::{BannerKind, render_banner_toast},
};
pub use graphics::{
    EncodedHdImage, GraphicsProtocol, RgbaFrame, clear_hd_sequence, encode_hd_image,
    render_frame_halfblocks,
};
pub use history::InputHistory;
pub use i18n::{
    FALLBACK_LOCALE, SUPPORTED_LOCALES, detect_locale, extract_toml_keys, normalize_locale,
};
pub use terminal::{
    SplitRowReanchor, TerminalEvent, TerminalSession, collect_rect_line_tails,
    collect_split_reanchors, flush_line_tails, flush_split_reanchors, map_terminal_event,
    normalize_altgr_key,
};
pub use text::{
    format_date, format_hhmm, init_local_offset, sanitize_multiline_text, sanitize_terminal_text,
    truncate_to_width,
};
pub use theme::{Theme, ThemePreset};
