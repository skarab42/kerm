//! Shared `/theme` live-preview modal picker state, key reducer, and renderer (`● ● ● ●`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{Theme, ThemePreset, build_help_bar_line, modal_footer_esc_rect, render_modal_frame};

/// Live-preview `/theme` modal state shared across all `kerm` TUI applications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePickerState {
    /// Theme preset active before opening the picker (restored on `Esc` / cancel).
    pub original: ThemePreset,
    /// Highlighted row index into [`ThemePreset::ALL`].
    pub selected: usize,
}

/// Action outcome produced by [`ThemePickerState::handle_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePickerOutcome {
    /// Highlight moved; caller should preview this preset live without persisting.
    Preview(ThemePreset),
    /// User confirmed; caller should apply, close modal, and persist this preset.
    Apply(ThemePreset),
    /// User canceled; caller should restore this original preset and close modal.
    Cancel(ThemePreset),
    /// Key was not handled by the picker.
    Unhandled,
}

impl ThemePickerState {
    /// Creates a picker initialized at `current`.
    #[must_use]
    pub fn open(current: ThemePreset) -> Self {
        let selected = ThemePreset::ALL
            .iter()
            .position(|&p| p == current)
            .unwrap_or(0);
        Self {
            original: current,
            selected,
        }
    }

    /// Moves selection by `delta` (wrapping around) and returns the newly highlighted preset.
    pub fn move_by(&mut self, delta: isize) -> Option<ThemePreset> {
        let count = ThemePreset::ALL.len();
        if count == 0 {
            return None;
        }
        let next = (self.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
        let idx = usize::try_from(next).ok()?;
        let &preset = ThemePreset::ALL.get(idx)?;
        self.selected = idx;
        Some(preset)
    }

    /// Returns the currently highlighted preset (falling back to `original`).
    #[must_use]
    pub fn current_selection(&self) -> ThemePreset {
        ThemePreset::ALL
            .get(self.selected)
            .copied()
            .unwrap_or(self.original)
    }

    /// Processes a keyboard event (`Esc`/`q`, `Enter`, `Tab`/`Down`/`j`/`Ctrl+N`, `BackTab`/`Up`/`k`/`Ctrl+P`).
    pub fn handle_key(&mut self, key: KeyEvent) -> ThemePickerOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => ThemePickerOutcome::Cancel(self.original),
            KeyCode::Enter => ThemePickerOutcome::Apply(self.current_selection()),
            KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => self
                .move_by(1)
                .map_or(ThemePickerOutcome::Unhandled, ThemePickerOutcome::Preview),
            KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => self
                .move_by(-1)
                .map_or(ThemePickerOutcome::Unhandled, ThemePickerOutcome::Preview),
            KeyCode::Char('n') if ctrl => self
                .move_by(1)
                .map_or(ThemePickerOutcome::Unhandled, ThemePickerOutcome::Preview),
            KeyCode::Char('p') if ctrl => self
                .move_by(-1)
                .map_or(ThemePickerOutcome::Unhandled, ThemePickerOutcome::Preview),
            _ => ThemePickerOutcome::Unhandled,
        }
    }
}

/// Localized labels passed into [`render_theme_picker_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct ThemePickerLabels<'a> {
    /// Modal title (e.g. `"Choose theme"`).
    pub title: &'a str,
    /// Tag shown next to the active theme (e.g. `"current"`).
    pub current: &'a str,
    /// Footer label for preview navigation.
    pub preview: &'a str,
    /// Footer label for applying the theme.
    pub apply: &'a str,
    /// Footer label for canceling & reverting.
    pub cancel: &'a str,
}

/// Recorded hit-test rectangles returned by [`render_theme_picker_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePickerLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Theme rows list bounds (1 row per [`ThemePreset::ALL`] entry).
    pub list: Rect,
    /// Footer help-bar bounds.
    pub footer: Rect,
    /// Hit-rect of the `[Esc]` cancel cue in the footer.
    pub cancel_btn: Option<Rect>,
}

/// Renders the canonical `/theme` live-preview picker modal shared across all `kerm` apps.
pub fn render_theme_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: ThemePickerState,
    labels: &ThemePickerLabels<'_>,
    theme: &Theme,
) -> ThemePickerLayout {
    let modal_height = u16::try_from(ThemePreset::ALL.len().saturating_add(6)).unwrap_or(10);
    let modal = render_modal_frame(frame, area, (50, modal_height), labels.title, theme);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(modal.inner);

    let lines: Vec<Line<'static>> = ThemePreset::ALL
        .iter()
        .enumerate()
        .map(|(idx, &preset)| {
            theme_picker_row_line(
                preset,
                idx == picker.selected,
                preset == picker.original,
                labels.current,
                theme,
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    let bindings = [
        ("Tab/↑↓", labels.preview),
        ("↵", labels.apply),
        ("Esc", labels.cancel),
    ];
    let cancel_btn = modal_footer_esc_rect(chunks[2], &bindings);
    let footer = build_help_bar_line(&bindings, theme);
    frame.render_widget(Paragraph::new(footer), chunks[2]);

    ThemePickerLayout {
        modal: modal.outer,
        list: chunks[0],
        footer: chunks[2],
        cancel_btn,
    }
}

/// Builds a single `/theme` live-preview picker row with 4 color swatches (`● ● ● ●`).
#[must_use]
pub fn theme_picker_row_line(
    preset: ThemePreset,
    selected: bool,
    is_original: bool,
    current_label: &str,
    active_theme: &Theme,
) -> Line<'static> {
    let swatch = Theme::resolve(preset, active_theme.monochrome);
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        active_theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(active_theme.text)
    };

    let mut spans = vec![
        Span::styled(format!("{marker}{:<10}", preset.as_str()), name_style),
        Span::raw("  "),
        Span::styled("● ", Style::default().fg(swatch.accent)),
        Span::styled("● ", Style::default().fg(swatch.accent_secondary)),
        Span::styled("● ", Style::default().fg(swatch.badge_unread)),
        Span::styled("●", Style::default().fg(swatch.badge_mention)),
    ];
    if is_original {
        spans.push(Span::styled(
            format!("  ({current_label})"),
            Style::default().fg(active_theme.text_muted),
        ));
    }
    Line::from(spans)
}
