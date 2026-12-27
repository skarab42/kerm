//! Shared slash-command and inline token completion strip and ghost-text widgets.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::TextArea;

use crate::{
    CompletionVisibility, ComposerStyle, SlashCompletion, Theme, clear_surface_rect,
    completion::{char_col_to_byte, detect_inline_token, replace_inline_token},
    ghost_suffix, sanitize_terminal_text, truncate_to_width,
};

/// Clears `area` and renders the inline `[Tab] ...` completion suggestion strip,
/// truncating cleanly to `area.width` so wide emojis never overflow or misalign.
fn render_completion_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    active_idx: usize,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    clear_surface_rect(frame, area, theme.surface_elevated);
    let max_width = usize::from(area.width);
    let prefix = "  [Tab] ";
    let mut used = Span::raw(prefix).width();
    if used >= max_width {
        return;
    }

    let mut spans = vec![Span::styled(
        prefix,
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    )];

    for (idx, item) in completions.iter().take(8).enumerate() {
        let sep = if idx > 0 { 2 } else { 0 };
        if used.saturating_add(sep) >= max_width {
            break;
        }
        let clean = sanitize_terminal_text(&item.label);
        let remaining = max_width.saturating_sub(used.saturating_add(sep));
        let label = truncate_to_width(&clean, remaining);
        let label_w = Span::raw(&label).width();
        if label_w == 0 {
            break;
        }
        if idx > 0 {
            spans.push(Span::raw("  "));
            used = used.saturating_add(2);
        }
        let style = if idx == active_idx {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(label, style));
        used = used.saturating_add(label_w);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn active_completion_index(textarea: &TextArea<'_>, completions: &[SlashCompletion]) -> usize {
    let cursor = textarea.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let Some(line) = textarea.lines().get(row).map(String::as_str) else {
        return 0;
    };
    if textarea.lines().len() == 1
        && let Some(pos) = completions.iter().position(|c| c.insert == line)
    {
        return pos;
    }
    let (_, end_byte) = char_col_to_byte(line, col);
    let prefix = &line[..end_byte];
    completions
        .iter()
        .position(|c| ends_with_boundary_token(prefix, &c.insert))
        .unwrap_or(0)
}

fn ends_with_boundary_token(prefix: &str, candidate: &str) -> bool {
    let Some(before) = prefix.strip_suffix(candidate) else {
        return false;
    };
    before.is_empty() || before.chars().last().is_some_and(char::is_whitespace)
}

struct DetailLineBuilder {
    spans: Vec<Span<'static>>,
    used: usize,
    max_width: usize,
}

impl DetailLineBuilder {
    fn push(&mut self, sep: &str, text: &str, style: Style) {
        let sep_w = Span::raw(sep).width();
        if self.used.saturating_add(sep_w) >= self.max_width {
            return;
        }
        let trimmed = truncate_to_width(text, self.max_width.saturating_sub(self.used + sep_w));
        let text_w = Span::raw(&trimmed).width();
        if text_w == 0 {
            return;
        }
        if !sep.is_empty() {
            self.spans.push(Span::styled(sep.to_owned(), style));
        }
        self.spans.push(Span::styled(trimmed, style));
        self.used = self.used.saturating_add(sep_w + text_w);
    }
}

/// Clears `area` and renders the anchored 1-line detail bar for the active completion's
/// `hint` and/or `description`, returning `true` when metadata was rendered.
fn render_completion_detail(
    frame: &mut Frame<'_>,
    area: Rect,
    item: &SlashCompletion,
    theme: &Theme,
) -> bool {
    let clean_hint = item
        .hint
        .as_deref()
        .map(sanitize_terminal_text)
        .filter(|s| !s.is_empty());
    let clean_desc = item
        .description
        .as_deref()
        .map(sanitize_terminal_text)
        .filter(|s| !s.is_empty());
    if clean_hint.is_none() && clean_desc.is_none() {
        return false;
    }

    clear_surface_rect(frame, area, theme.surface_elevated);
    let max_width = usize::from(area.width);
    let indent = "  ";
    let used = Span::raw(indent).width();
    if used >= max_width {
        return true;
    }

    let mut line = DetailLineBuilder {
        spans: vec![Span::raw(indent)],
        used,
        max_width,
    };
    let clean_label = sanitize_terminal_text(&item.label);
    line.push(
        "",
        &clean_label,
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    if let Some(hint) = clean_hint {
        line.push(" ", &hint, Style::default().fg(theme.accent_secondary));
    }
    if let Some(desc) = clean_desc {
        line.push(" — ", &desc, Style::default().fg(theme.text_muted));
    }

    frame.render_widget(Paragraph::new(Line::from(line.spans)), area);
    true
}

/// Renders only the 1-line `[Tab] ...` completion strip into `area` without painting a detail
/// bar above `area` (ideal for compact modal inputs where the row above is the input itself).
pub fn render_inline_completion_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    if completions.is_empty() || area.height == 0 {
        return;
    }
    let strip_area = Rect::new(area.x, area.y, area.width, 1);
    let active_idx = active_completion_index(textarea, completions);
    render_completion_strip(frame, strip_area, active_idx, completions, theme);
}

/// Renders the completion strip into `slot_area` when `completions` is non-empty, plus an
/// anchored 1-line detail bar immediately above when the active completion carries a `hint` or
/// `description`.
///
/// Returns the `y` coordinate immediately above the rendered overlay (or the bottom of
/// `slot_area` when empty) for stacking floating toast banners.
pub fn render_completion_slot(
    frame: &mut Frame<'_>,
    slot_area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) -> u16 {
    if completions.is_empty() {
        return slot_area.y.saturating_add(slot_area.height);
    }
    let strip_area = Rect::new(slot_area.x, slot_area.y, slot_area.width, 1);
    let active_idx = active_completion_index(textarea, completions);
    render_completion_strip(frame, strip_area, active_idx, completions, theme);
    if slot_area.y > 0
        && let Some(active) = completions.get(active_idx)
    {
        let detail_area = Rect::new(slot_area.x, slot_area.y - 1, slot_area.width, 1);
        if render_completion_detail(frame, detail_area, active, theme) {
            return detail_area.y;
        }
    }
    strip_area.y
}

/// Active inline ghost-text completion eligible for rendering or right-arrow acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveGhost<'a> {
    /// Text on the cursor's current row.
    pub line: &'a str,
    /// Zero-based row index of the cursor inside the composer.
    pub row: usize,
    /// Zero-based char index where the replacement begins on `row`.
    pub start_char: usize,
    /// Zero-based char index of the cursor on `row`.
    pub end_char: usize,
    /// Dimmed suffix extending the current command or inline token.
    pub suffix: String,
    /// Replacement string from the top completion candidate.
    pub insert: &'a str,
}

/// Resolves the active inline ghost-text completion for the cursor's current row when the
/// cursor is at the end of that row.
///
/// Works for both single-line slash commands and inline `@mention` / `:emoji:` tokens
/// (including multi-line buffers).
#[must_use]
pub fn active_ghost_completion<'a>(
    textarea: &'a TextArea<'_>,
    completions: &'a [SlashCompletion],
) -> Option<ActiveGhost<'a>> {
    let cursor = textarea.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let line = textarea.lines().get(row)?.as_str();
    let line_chars = line.chars().count();
    if col < line_chars {
        return None;
    }
    let insert = completions.first()?.insert.as_str();
    if textarea.lines().len() == 1
        && let Some(suffix) = ghost_suffix(line, completions)
    {
        return Some(ActiveGhost {
            line,
            row,
            start_char: 0,
            end_char: line_chars,
            suffix,
            insert,
        });
    }
    let token = detect_inline_token(line, col)?;
    let (_, start_byte) = char_col_to_byte(line, token.start_char);
    let token_slice = &line[start_byte..];
    let suffix = ghost_suffix(token_slice, completions)?;
    Some(ActiveGhost {
        line,
        row,
        start_char: token.start_char,
        end_char: token.end_char,
        suffix,
        insert,
    })
}

/// Accepts the active inline ghost-text completion if visible and eligible, replacing only
/// the active command or inline token on the cursor's current row.
pub fn accept_ghost_completion(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    completions: &[SlashCompletion],
    visibility: CompletionVisibility,
) -> bool {
    if visibility != CompletionVisibility::Visible {
        return false;
    }
    let Some((start_char, end_char, insert)) = active_ghost_completion(textarea, completions)
        .map(|ghost| (ghost.start_char, ghost.end_char, ghost.insert.to_owned()))
    else {
        return false;
    };
    replace_inline_token(textarea, style, start_char, end_char, &insert);
    true
}

/// Renders the dim inline ghost-text suffix at the end of the cursor's current row when the
/// cursor is at the end of the line.
pub fn render_ghost_text(
    frame: &mut Frame<'_>,
    textarea_area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    let Some(ghost) = active_ghost_completion(textarea, completions) else {
        return;
    };
    if textarea.lines().len() > usize::from(textarea_area.height) {
        return;
    }
    let row_offset = u16::try_from(ghost.row).unwrap_or(u16::MAX);
    if row_offset >= textarea_area.height {
        return;
    }
    let offset = u16::try_from(Span::raw(ghost.line).width().saturating_add(1)).unwrap_or(u16::MAX);
    if offset >= textarea_area.width {
        return;
    }
    let ghost_area = Rect::new(
        textarea_area.x.saturating_add(offset),
        textarea_area.y.saturating_add(row_offset),
        textarea_area.width.saturating_sub(offset),
        1,
    );
    let safe_suffix = sanitize_terminal_text(&ghost.suffix);
    let trimmed = truncate_to_width(&safe_suffix, usize::from(ghost_area.width));
    let span = Span::styled(
        trimmed,
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::DIM),
    );
    frame.render_widget(Paragraph::new(Line::from(span)), ghost_area);
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};
    use ratatui_textarea::{CursorMove, TextArea};

    use super::{ActiveGhost, active_ghost_completion, render_completion_slot, render_ghost_text};
    use crate::{SlashCompletion, Theme};

    #[test]
    fn active_ghost_completion_handles_slash_and_multiline_inline_tokens() {
        let slash = vec![SlashCompletion::new("/theme", "/theme ")];

        let mut ta = TextArea::default();
        ta.insert_str("/th");
        assert_eq!(
            active_ghost_completion(&ta, &slash),
            Some(ActiveGhost {
                line: "/th",
                row: 0,
                start_char: 0,
                end_char: 3,
                suffix: "eme".to_owned(),
                insert: "/theme ",
            })
        );

        // Cursor not at end of line -> ineligible
        ta.move_cursor(CursorMove::Back);
        assert_eq!(active_ghost_completion(&ta, &slash), None);

        // Multi-line slash buffer -> ineligible for slash completions
        ta.move_cursor(CursorMove::End);
        ta.insert_newline();
        assert_eq!(active_ghost_completion(&ta, &slash), None);

        // Multi-line inline @mention -> eligible on current row!
        let mentions = vec![SlashCompletion::new("@alice", "@alice ")];
        ta.insert_str("ping @al");
        assert_eq!(
            active_ghost_completion(&ta, &mentions),
            Some(ActiveGhost {
                line: "ping @al",
                row: 1,
                start_char: 5,
                end_char: 8,
                suffix: "ice".to_owned(),
                insert: "@alice ",
            })
        );
    }

    #[test]
    fn ghost_text_sanitizes_ansi_escape_sequences() -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(40, 1))?;
        let mut textarea = TextArea::default();
        textarea.insert_str("/join ");
        let completions = vec![SlashCompletion::new(
            "general",
            "/join \x1b[31mgeneral\x1b[0m",
        )];
        let theme = Theme::monochrome();

        terminal.draw(|frame| {
            render_ghost_text(frame, frame.area(), &textarea, &completions, &theme);
        })?;

        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert!(rendered.contains("general"));
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.chars().any(char::is_control));
        Ok(())
    }

    #[test]
    fn render_ghost_text_places_inline_emoji_suffix_on_second_row()
    -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(40, 2))?;
        let mut textarea = TextArea::new(vec!["line 1".to_owned(), "ship :roc".to_owned()]);
        textarea.move_cursor(CursorMove::Jump(1, 9));
        let completions = vec![SlashCompletion::new("🚀 :rocket:", ":rocket: ")];
        let theme = Theme::monochrome();

        terminal.draw(|frame| {
            render_ghost_text(frame, frame.area(), &textarea, &completions, &theme);
        })?;

        let buf = terminal.backend().buffer();
        let row1: String = (0..40).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(
            row1.contains("ket:"),
            "expected ghost suffix on row 1: {row1:?}"
        );
        Ok(())
    }

    #[test]
    fn render_completion_slot_truncates_wide_emojis_and_returns_slot_bounds()
    -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(30, 4))?;
        let mut textarea = TextArea::default();
        textarea.insert_str("hi :roc");
        let slot = ratatui::layout::Rect::new(0, 2, 30, 1);
        let theme = Theme::monochrome();
        let completions = vec![
            SlashCompletion::new("🚀 :rocket:", ":rocket: "),
            SlashCompletion::new("🪨 :rock:", ":rock: "),
        ];

        let mut empty_bottom = 0;
        let mut active_bottom = 0;
        terminal.draw(|frame| {
            empty_bottom = render_completion_slot(frame, slot, &textarea, &[], &theme);
            active_bottom = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        assert_eq!(empty_bottom, 3);
        assert_eq!(active_bottom, 2);

        let buf = terminal.backend().buffer();
        let strip_row: String = (0..30).map(|x| buf[(x, 2)].symbol()).collect();
        assert!(strip_row.contains("[Tab]"));
        assert!(strip_row.contains(":rocket:"));
        Ok(())
    }

    #[test]
    fn render_completion_slot_renders_detail_bar_above_strip_and_returns_detail_y()
    -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(80, 5))?;
        let mut textarea = TextArea::default();
        textarea.insert_str("/sh");
        let slot = ratatui::layout::Rect::new(0, 3, 80, 1);
        let theme = Theme::monochrome();
        let completions = vec![SlashCompletion::new("/shrug", "/shrug ").with_meta(
            Some("[message]".to_owned()),
            Some("Appends ¯\\_(ツ)_/¯".to_owned()),
        )];

        let mut top_y = 0;
        terminal.draw(|frame| {
            top_y = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        assert_eq!(top_y, 2);

        let buf = terminal.backend().buffer();
        let detail_row: String = (0..80).map(|x| buf[(x, 2)].symbol()).collect();
        let strip_row: String = (0..80).map(|x| buf[(x, 3)].symbol()).collect();
        assert!(
            detail_row.contains("/shrug [message] — Appends"),
            "expected detail bar above strip, got: {detail_row:?}"
        );
        assert!(strip_row.contains("[Tab]") && strip_row.contains("/shrug"));
        Ok(())
    }

    #[test]
    fn render_completion_slot_handles_narrow_truncation_and_zero_y_guard()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::monochrome();
        let mut textarea = TextArea::default();
        textarea.insert_str("/sh");
        let completions = vec![SlashCompletion::new("/shrug", "/shrug ").with_meta(
            Some("[message_with_🚀_wide]".to_owned()),
            Some("\x1b[31mA very long remote description that must truncate\x1b[0m".to_owned()),
        )];

        // Narrow 30-column terminal truncates cleanly and strips ANSI escapes.
        let mut narrow = Terminal::new(TestBackend::new(30, 3))?;
        let mut narrow_y = 0;
        narrow.draw(|frame| {
            let slot = ratatui::layout::Rect::new(0, 2, 30, 1);
            narrow_y = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        assert_eq!(narrow_y, 1);
        let narrow_buf = narrow.backend().buffer();
        let detail_row: String = (0..30).map(|x| narrow_buf[(x, 1)].symbol()).collect();
        assert!(detail_row.contains("/shrug"));
        assert!(!detail_row.contains('\x1b'));

        // slot_area.y == 0 must not underflow or panic, and returns 0.
        let mut top = Terminal::new(TestBackend::new(80, 2))?;
        let mut zero_y = 99;
        top.draw(|frame| {
            let slot = ratatui::layout::Rect::new(0, 0, 80, 1);
            zero_y = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        assert_eq!(zero_y, 0);
        Ok(())
    }

    #[test]
    fn completion_overlays_paint_surface_elevated_and_respect_no_color()
    -> Result<(), std::convert::Infallible> {
        use ratatui::style::Color;

        let theme = Theme::from_preset(crate::ThemePreset::Charm);
        let expected_bg = theme
            .surface_elevated
            .unwrap_or_else(|| unreachable!("Charm has surface_elevated"));
        let mut textarea = TextArea::default();
        textarea.insert_str("/sh");
        let completions = vec![
            SlashCompletion::new("/shrug", "/shrug ")
                .with_meta(Some("[msg]".to_owned()), Some("Appends shrug".to_owned())),
        ];

        let mut term = Terminal::new(TestBackend::new(60, 5))?;
        term.draw(|frame| {
            let slot = ratatui::layout::Rect::new(0, 3, 60, 1);
            let _ = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        let buf = term.backend().buffer();
        assert_eq!(buf[(0, 2)].bg, expected_bg);
        assert_eq!(buf[(0, 3)].bg, expected_bg);

        let mono = Theme::monochrome();
        let mut mono_term = Terminal::new(TestBackend::new(60, 5))?;
        mono_term.draw(|frame| {
            let slot = ratatui::layout::Rect::new(0, 3, 60, 1);
            let _ = render_completion_slot(frame, slot, &textarea, &completions, &mono);
        })?;
        for cell in mono_term.backend().buffer().content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        Ok(())
    }
}
