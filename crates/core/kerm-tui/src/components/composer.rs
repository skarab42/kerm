//! Open multi-line composer (`  ❯ ` + `ratatui-textarea`) shared across `kerm` TUIs.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::{CursorMove, TextArea};

mod line_edit;

pub use line_edit::{apply_composer_paste, apply_line_key, apply_line_paste};

use super::completion::active_ghost_completion;
use crate::{
    CompletionVisibility, InputHistory, SlashCompletion, Theme, next_completion, prev_completion,
};

/// Visual styling and focus state applied to a shared composer [`TextArea`].
#[derive(Debug, Clone, Copy)]
pub struct ComposerStyle<'a> {
    /// Active color palette.
    pub theme: &'a Theme,
    /// Placeholder text displayed when the composer is empty.
    pub placeholder: &'a str,
    /// Whether the composer currently owns keyboard focus.
    pub focused: bool,
}

impl<'a> ComposerStyle<'a> {
    /// Creates a [`ComposerStyle`] from the active theme, placeholder text, and focus flag.
    #[must_use]
    pub const fn new(theme: &'a Theme, placeholder: &'a str, focused: bool) -> Self {
        Self {
            theme,
            placeholder,
            focused,
        }
    }
}

/// Outcome returned by [`handle_composer_edit_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerKeyOutcome {
    /// Unmodified `Enter` pressed — caller should submit the composer contents.
    Submit,
    /// Key was consumed by clear (`Ctrl+U`), newline insertion, ghost acceptance, or history.
    Handled,
    /// Key was forwarded to [`apply_composer_key`] for regular editing.
    Edited,
}

/// Mutable state and styling context passed to [`handle_composer_edit_key`].
#[derive(Debug)]
pub struct ComposerContext<'a, 'b> {
    /// Active multi-line composer buffer.
    pub textarea: &'a mut TextArea<'static>,
    /// Input/command history state for the composer.
    pub history: &'a mut InputHistory,
    /// Slash-completion strip visibility state.
    pub visibility: &'a mut CompletionVisibility,
    /// Visual styling and focus state applied when replacing the textarea buffer.
    pub style: ComposerStyle<'b>,
}

/// Sets the composer cursor style to reflect whether the composer currently owns focus.
pub fn set_composer_cursor(textarea: &mut TextArea<'_>, theme: &Theme, focused: bool) {
    let style = if focused {
        theme.pill_style()
    } else {
        Style::default()
    };
    textarea.set_cursor_style(style);
}

/// Applies theme colors, placeholder text, and focus-aware cursor styling to a composer [`TextArea`].
pub fn configure_composer_textarea(textarea: &mut TextArea<'_>, style: ComposerStyle<'_>) {
    textarea.set_placeholder_text(style.placeholder);
    textarea.set_placeholder_style(Style::default().fg(style.theme.text_muted));
    textarea.set_cursor_line_style(Style::default());
    textarea.set_style(Style::default().fg(style.theme.text));
    set_composer_cursor(textarea, style.theme, style.focused);
}

/// Creates a new [`TextArea`] preconfigured with theme colors, placeholder text, and cursor style.
#[must_use]
pub fn new_composer_textarea(style: ComposerStyle<'_>) -> TextArea<'static> {
    let mut textarea = TextArea::default();
    configure_composer_textarea(&mut textarea, style);
    textarea
}

/// Replaces `textarea` with a freshly styled [`TextArea`] containing `text`.
///
/// When `cursor_at_start` is `true`, places the cursor at the end of the first row (used when
/// stepping backward into multi-line history entries so consecutive `Up` presses keep navigating).
pub fn replace_composer_text(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    text: &str,
    cursor_at_start: bool,
) {
    let mut fresh = new_composer_textarea(style);
    fresh.insert_str(text);
    if cursor_at_start {
        fresh.move_cursor(CursorMove::Top);
        fresh.move_cursor(CursorMove::End);
    }
    *textarea = fresh;
}

/// Returns `true` when `key` requests a literal newline inside a multi-line composer
/// (`Shift+Enter`, `Alt+Enter`, or `Ctrl+J`).
#[must_use]
pub const fn is_composer_newline_key(key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Enter => {
            key.modifiers.contains(KeyModifiers::SHIFT) || key.modifiers.contains(KeyModifiers::ALT)
        }
        KeyCode::Char('j') => key.modifiers.contains(KeyModifiers::CONTROL),
        _ => false,
    }
}

/// Cycles slash-command completions forward (`direction >= 0`) or backward (`direction < 0`)
/// and replaces the composer text on match.
fn try_autocomplete_slash(
    textarea: &mut TextArea<'static>,
    history: &mut InputHistory,
    style: ComposerStyle<'_>,
    completions: &[SlashCompletion],
    direction: isize,
) -> bool {
    let current = textarea.lines().join("\n");
    let replacement = if direction >= 0 {
        next_completion(&current, completions)
    } else {
        prev_completion(&current, completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };
    history.reset_navigation();
    replace_composer_text(textarea, style, replacement, false);
    true
}

/// Handles `Tab` (`reverse = false`) or `BackTab` (`reverse = true`) slash completion.
///
/// Ignores `BackTab` while completions are dismissed, cycles slash-command completions,
/// and restores [`CompletionVisibility::Visible`] when a completion is applied.
pub fn handle_composer_tab_key(
    ctx: &mut ComposerContext<'_, '_>,
    completions: &[SlashCompletion],
    reverse: bool,
) -> bool {
    if reverse && *ctx.visibility != CompletionVisibility::Visible {
        return false;
    }
    let direction = if reverse { -1 } else { 1 };
    let applied =
        try_autocomplete_slash(ctx.textarea, ctx.history, ctx.style, completions, direction);
    if applied {
        *ctx.visibility = CompletionVisibility::Visible;
    }
    applied
}

/// Accepts the active inline ghost-text completion if visible and eligible, replacing the
/// composer text and resetting history navigation.
fn try_accept_ghost_completion(
    textarea: &mut TextArea<'static>,
    history: &mut InputHistory,
    style: ComposerStyle<'_>,
    completions: &[SlashCompletion],
    visibility: CompletionVisibility,
) -> bool {
    if visibility != CompletionVisibility::Visible {
        return false;
    }
    let Some(insert) =
        active_ghost_completion(textarea, completions).map(|ghost| ghost.insert.to_owned())
    else {
        return false;
    };
    history.reset_navigation();
    replace_composer_text(textarea, style, &insert, false);
    true
}

/// Navigates composer input history on unmodified `Up` (top row) and `Down` (bottom row while
/// browsing), replacing the composer text with the recalled entry.
fn try_navigate_history(
    textarea: &mut TextArea<'static>,
    history: &mut InputHistory,
    style: ComposerStyle<'_>,
    key: KeyEvent,
) -> bool {
    if key.modifiers != KeyModifiers::NONE {
        return false;
    }
    let row = textarea.cursor().0;
    match key.code {
        KeyCode::Up if row == 0 => {
            let current = textarea.lines().join("\n");
            if let Some(entry) = history.older(&current) {
                replace_composer_text(textarea, style, &entry, true);
                return true;
            }
            false
        }
        KeyCode::Down
            if history.is_browsing() && row.saturating_add(1) >= textarea.lines().len() =>
        {
            if let Some(entry) = history.newer() {
                replace_composer_text(textarea, style, &entry, false);
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Dispatches shared multi-line composer editing keys.
///
/// Handles `Ctrl+U` clear, newline insertion, `Enter` submit, `Right` ghost-completion acceptance,
/// `Up`/`Down` history navigation, and fallback editing via [`apply_composer_key`].
#[must_use]
pub fn handle_composer_edit_key(
    ctx: &mut ComposerContext<'_, '_>,
    completions: &[SlashCompletion],
    key: KeyEvent,
) -> ComposerKeyOutcome {
    if key.code == KeyCode::Char('u') && key.modifiers.contains(KeyModifiers::CONTROL) {
        ctx.history.reset_navigation();
        *ctx.visibility = CompletionVisibility::Visible;
        replace_composer_text(ctx.textarea, ctx.style, "", false);
        return ComposerKeyOutcome::Handled;
    }
    if is_composer_newline_key(key) {
        ctx.history.reset_navigation();
        ctx.textarea.insert_newline();
        return ComposerKeyOutcome::Handled;
    }
    if key.code == KeyCode::Enter {
        return ComposerKeyOutcome::Submit;
    }
    if key.code == KeyCode::Right
        && key.modifiers == KeyModifiers::NONE
        && try_accept_ghost_completion(
            ctx.textarea,
            ctx.history,
            ctx.style,
            completions,
            *ctx.visibility,
        )
    {
        return ComposerKeyOutcome::Handled;
    }
    if try_navigate_history(ctx.textarea, ctx.history, ctx.style, key) {
        return ComposerKeyOutcome::Handled;
    }
    *ctx.visibility = CompletionVisibility::Visible;
    ctx.history.reset_navigation();
    apply_composer_key(ctx.textarea, key);
    ComposerKeyOutcome::Edited
}

/// Applies a [`KeyEvent`] to a [`TextArea`] composer with cross-platform word deletion.
///
/// Normalizes `Alt+Backspace` (macOS `Option+Backspace`), `Ctrl+Backspace`, `Alt+Delete`, and
/// `Ctrl+Delete` before delegating to [`TextArea::input`]. Returns `true` if the buffer changed.
pub fn apply_composer_key(textarea: &mut TextArea<'_>, key: KeyEvent) -> bool {
    if key.kind == KeyEventKind::Release {
        return false;
    }
    let has_word_mod =
        key.modifiers.contains(KeyModifiers::ALT) || key.modifiers.contains(KeyModifiers::CONTROL);
    if has_word_mod {
        match key.code {
            KeyCode::Backspace | KeyCode::Char('\x7f') => return textarea.delete_word(),
            KeyCode::Delete => return textarea.delete_next_word(),
            _ => {}
        }
    }
    textarea.input(key)
}

/// Computes the vertical height (in rows) for [`render_open_composer`]:
/// `1..=4` text lines plus `2` rows of top/bottom breathing room.
#[must_use]
pub fn composer_height(textarea: &TextArea<'_>) -> u16 {
    let lines = u16::try_from(textarea.lines().len().clamp(1, 4)).unwrap_or(1);
    lines.saturating_add(2)
}

/// Renders the open composer (`1`-row top/bottom breathing room, 4-col `  ❯ ` prompt,
/// and `textarea`) and returns the inner `textarea` rectangle (for optional ghost completions).
pub fn render_open_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    focused: bool,
    textarea: &TextArea<'_>,
    theme: &Theme,
) -> Rect {
    let inner = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(2).max(1),
    );
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(inner);

    let prompt_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else if theme.monochrome {
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::DIM)
    } else {
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::BOLD)
    };
    let prompt = Line::from(Span::styled("  ❯ ", prompt_style));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(textarea, cols[1]);
    cols[1]
}

#[cfg(test)]
mod tests;
