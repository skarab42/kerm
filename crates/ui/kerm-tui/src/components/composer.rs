//! Frameless multi-line composer (`┃ ❯ ` + `ratatui-textarea`) shared across `kerm` TUIs.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::{CursorMove, TextArea};
use termina::event::{KeyCode, KeyEvent, KeyEventKind, Modifiers};

mod line_edit;

use line_edit::key_event_to_textarea_input;
pub use line_edit::{apply_composer_paste, apply_line_key, apply_line_paste};

use super::completion::accept_ghost_completion;
use crate::{
    CompletionVisibility, InputHistory, SlashCompletion, Theme, fill_surface, input_accent_bar,
    next_completion, prev_completion,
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

/// Mutable state and styling context shared by composer helpers
/// ([`handle_composer_tab_key`], [`step_composer_history`], [`apply_composer_fallback_key`]).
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

impl<'a, 'b> ComposerContext<'a, 'b> {
    /// Creates a [`ComposerContext`] from mutable composer state and styling.
    #[must_use]
    pub const fn new(
        textarea: &'a mut TextArea<'static>,
        history: &'a mut InputHistory,
        visibility: &'a mut CompletionVisibility,
        style: ComposerStyle<'b>,
    ) -> Self {
        Self {
            textarea,
            history,
            visibility,
            style,
        }
    }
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

/// Replaces `textarea` with a freshly styled [`TextArea`] containing sanitized `text`.
///
/// Strips ANSI/OSC escape sequences and C0/C1 control characters while preserving newlines and
/// legitimate Unicode. When `cursor_at_start` is `true`, places the cursor at the end of the first
/// row (used when stepping backward into multi-line history entries so consecutive `Up` presses
/// keep navigating).
pub fn replace_composer_text(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    text: &str,
    cursor_at_start: bool,
) {
    let mut fresh = new_composer_textarea(style);
    apply_composer_paste(&mut fresh, text);
    if cursor_at_start {
        fresh.move_cursor(CursorMove::Top);
        fresh.move_cursor(CursorMove::End);
    }
    *textarea = fresh;
}

/// 0-based `(row, col)` Unicode scalar coordinate inside a composer [`TextArea`].
pub type ComposerPos = (usize, usize);

/// Replaces `textarea` with a freshly styled [`TextArea`] containing sanitized `text`, moves the
/// cursor to `(row, col)`, and restores `selection` when non-empty.
pub fn replace_composer_text_with_cursor_and_selection(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    text: &str,
    cursor: ComposerPos,
    selection: Option<(ComposerPos, ComposerPos)>,
) {
    let mut fresh = new_composer_textarea(style);
    apply_composer_paste(&mut fresh, text);
    let jump = |(r, c): ComposerPos| {
        let u = |v| u16::try_from(v).unwrap_or(u16::MAX);
        CursorMove::Jump(u(r), u(c))
    };
    if let Some((a, b)) = selection
        && a != b
    {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let (anchor, head) = if cursor == lo { (hi, lo) } else { (lo, hi) };
        fresh.move_cursor(jump(anchor));
        fresh.start_selection();
        fresh.move_cursor(jump(head));
    } else {
        fresh.move_cursor(jump(cursor));
    }
    *textarea = fresh;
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
/// active command or inline token and resetting history navigation.
fn try_accept_ghost_completion(
    textarea: &mut TextArea<'static>,
    history: &mut InputHistory,
    style: ComposerStyle<'_>,
    completions: &[SlashCompletion],
    visibility: CompletionVisibility,
) -> bool {
    if !accept_ghost_completion(textarea, style, completions, visibility) {
        return false;
    }
    history.reset_navigation();
    true
}

/// Steps composer input history backward (`older = true`, when cursor is on row 0) or forward
/// (`older = false`, when browsing on the last row), replacing the buffer with the recalled entry.
///
/// Returns `true` if a history entry was recalled, or `false` when the caller should fall back to
/// regular cursor movement / editing (e.g. moving between lines in a multi-line draft).
#[must_use]
pub fn step_composer_history(ctx: &mut ComposerContext<'_, '_>, older: bool) -> bool {
    let row = ctx.textarea.cursor().0;
    let recalled = if older && row == 0 {
        let current = ctx.textarea.lines().join("\n");
        ctx.history.older(&current).map(|entry| (entry, true))
    } else if !older
        && ctx.history.is_browsing()
        && row.saturating_add(1) >= ctx.textarea.lines().len()
    {
        ctx.history.newer().map(|entry| (entry, false))
    } else {
        None
    };
    let Some((entry, cursor_at_start)) = recalled else {
        return false;
    };
    replace_composer_text(ctx.textarea, ctx.style, &entry, cursor_at_start);
    true
}

/// Handles an unmatched composer key by accepting an inline ghost completion on unmodified `Right`
/// or forwarding the event to [`apply_composer_key`].
///
/// Returns `true` if the key was forwarded for regular editing (so callers may emit typing
/// indicators), or `false` if a ghost completion was accepted instead.
pub fn apply_composer_fallback_key(
    ctx: &mut ComposerContext<'_, '_>,
    completions: &[SlashCompletion],
    key: KeyEvent,
) -> bool {
    if key.code == KeyCode::Right
        && key.modifiers == Modifiers::NONE
        && try_accept_ghost_completion(
            ctx.textarea,
            ctx.history,
            ctx.style,
            completions,
            *ctx.visibility,
        )
    {
        return false;
    }
    *ctx.visibility = CompletionVisibility::Visible;
    ctx.history.reset_navigation();
    apply_composer_key(ctx.textarea, key);
    true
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
        key.modifiers.contains(Modifiers::ALT) || key.modifiers.contains(Modifiers::CONTROL);
    if has_word_mod {
        match key.code {
            KeyCode::Backspace | KeyCode::Char('\x7f') => return textarea.delete_word(),
            KeyCode::Delete => return textarea.delete_next_word(),
            _ => {}
        }
    }
    textarea.input(key_event_to_textarea_input(key))
}

/// Computes the vertical height (in rows) for [`render_open_composer`]:
/// `1..=4` text lines plus `2` rows of top/bottom breathing room.
#[must_use]
pub fn composer_height(textarea: &TextArea<'_>) -> u16 {
    let lines = u16::try_from(textarea.lines().len().clamp(1, 4)).unwrap_or(1);
    lines.saturating_add(2)
}

/// Renders the frameless composer (`surface_input` fill, full-height `┃`/`▎` left accent bar,
/// 4-col `┃ ❯ ` / `▎ ❯ ` prompt, and `textarea`) and returns the inner `textarea` rectangle
/// (for optional ghost completions).
pub fn render_open_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    focused: bool,
    textarea: &TextArea<'_>,
    theme: &Theme,
) -> Rect {
    fill_surface(frame, area, theme.surface_input);
    let (accent_glyph, accent_style) = input_accent_bar(focused, theme);
    crate::theme::paint_left_accent_column(frame, area, accent_glyph, accent_style);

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
    let prompt = Line::from(vec![
        Span::styled(accent_glyph, accent_style),
        Span::styled(" ❯ ", prompt_style),
    ]);
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(textarea, cols[1]);
    cols[1]
}

#[cfg(test)]
mod tests;
