//! TUI `TextArea` and `ThemeRegistry` wrappers over [`kerm_app::completion`].

#[cfg(test)]
mod tests;

pub use kerm_app::completion::{
    CommandDef, CompletionVisibility, InlineCycleState, InlineToken, InlineTriggerKind,
    MIN_EMOJI_QUERY_LEN, SlashCompletion, SlashInput, char_col_to_byte, complete_command_names,
    complete_from_list, complete_named_subcommands, complete_theme_names, complete_update_arg,
    detect_inline_token, dispatch_slash_completion, ghost_suffix, next_completion,
    parse_slash_input, prev_completion,
};
use ratatui_textarea::{CursorMove, TextArea};

use crate::{
    components::composer::{ComposerStyle, configure_composer_textarea},
    keymap::KeymapRegistry,
    theme::ThemeRegistry,
};

/// Fuzzy-completes a `/theme <arg>` argument against all registered themes plus `new`, `edit`,
/// and `reload`.
#[must_use]
pub fn complete_theme_arg(arg: &str, registry: &ThemeRegistry) -> Vec<SlashCompletion> {
    let names = registry.entries().iter().map(|entry| entry.name.as_str());
    complete_theme_names(arg, names)
}

/// Fuzzy-completes a `/keymap <arg>` argument against all registered keymaps plus `new`, `edit`,
/// `reload`, and `update`.
#[must_use]
pub fn complete_keymap_arg(arg: &str, registry: &KeymapRegistry) -> Vec<SlashCompletion> {
    let names = registry.entries().iter().map(|entry| entry.name.as_str());
    complete_named_subcommands("/keymap", arg, names, &["new", "edit", "reload", "update"])
}

/// Resolves the active inline token for `textarea`, preferring an active `Tab` cycle session
/// before scanning the text immediately before the cursor.
#[must_use]
pub fn active_inline_token<'a>(
    textarea: &'a TextArea<'_>,
    cycle: &'a InlineCycleState,
) -> Option<InlineToken<'a>> {
    let cursor = textarea.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let line = textarea.lines().get(row)?;
    if let Some(token) = cycle.active_token_for(row, col, line) {
        return Some(token);
    }
    detect_inline_token(line, col)
}

/// Replaces characters `[start_char..end_char]` on the cursor's current row with sanitized
/// `replacement`.
///
/// Strips ANSI/OSC escapes and control characters, preserves all other lines and surrounding text,
/// and positions the cursor right after the inserted text.
pub fn replace_inline_token(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    start_char: usize,
    end_char: usize,
    replacement: &str,
) {
    let cleaned = crate::sanitize_pasted_text(replacement, false);
    let row = textarea.cursor().0;
    let mut lines = textarea.lines().to_vec();
    if let Some(line) = lines.get_mut(row) {
        let (clamped_start, start_byte) = char_col_to_byte(line, start_char);
        let (_, end_byte) = char_col_to_byte(line, end_char.max(clamped_start));
        line.replace_range(start_byte..end_byte, &cleaned);
    }

    let mut fresh = TextArea::new(lines);
    configure_composer_textarea(&mut fresh, style);
    let target_col = start_char.saturating_add(cleaned.chars().count());
    let jump_row = u16::try_from(row).unwrap_or(u16::MAX);
    let jump_col = u16::try_from(target_col).unwrap_or(u16::MAX);
    fresh.move_cursor(CursorMove::Jump(jump_row, jump_col));
    *textarea = fresh;
}

/// Applies `Tab` (`reverse = false`) or `Shift+Tab` (`reverse = true`) inline completion on the
/// cursor's current row, updating `cycle` so repeated `Tab` presses cycle through `completions`.
pub fn apply_inline_tab_completion(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    cycle: &mut InlineCycleState,
    completions: &[SlashCompletion],
    reverse: bool,
) -> bool {
    let Some(token) = active_inline_token(textarea, cycle) else {
        return false;
    };
    let cursor = textarea.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let current = textarea
        .lines()
        .get(row)
        .and_then(|line| cycle.current_inserted_for(row, col, line))
        .unwrap_or("");
    let replacement = if reverse {
        prev_completion(current, completions)
    } else {
        next_completion(current, completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };

    let start_char = token.start_char;
    let end_char = token.end_char;
    let kind = token.kind;
    let query = token.query.to_owned();
    let inserted = crate::sanitize_pasted_text(replacement, false);

    replace_inline_token(textarea, style, start_char, end_char, &inserted);
    cycle.record(
        row,
        InlineToken {
            kind,
            start_char,
            end_char,
            query: &query,
        },
        inserted,
    );
    true
}
