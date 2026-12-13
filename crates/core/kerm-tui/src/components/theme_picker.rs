//! Shared `/theme` live-preview modal picker state, key reducer, and renderer (`● ● ● ●`).

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    list::{PickerPreset, PresetPickerState},
    modal::{PickerShellLayout, PickerShellSpec, render_picker_modal_shell},
};
use crate::{Theme, ThemePreset};

/// Live-preview `/theme` modal state shared across all `kerm` TUI applications.
pub type ThemePickerState = PresetPickerState<ThemePreset>;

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

impl PickerPreset for ThemePreset {
    const ALL: &'static [Self] = Self::ALL;
    type Outcome = ThemePickerOutcome;

    fn outcome_moved(item: Self) -> Self::Outcome {
        ThemePickerOutcome::Preview(item)
    }

    fn outcome_apply(item: Self) -> Self::Outcome {
        ThemePickerOutcome::Apply(item)
    }

    fn outcome_cancel(original: Self) -> Self::Outcome {
        ThemePickerOutcome::Cancel(original)
    }

    fn outcome_unhandled() -> Self::Outcome {
        ThemePickerOutcome::Unhandled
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
    let bindings = [
        ("Tab/↑↓", labels.preview),
        ("↵", labels.apply),
        ("Esc", labels.cancel),
    ];
    let PickerShellLayout {
        modal,
        list,
        footer,
        cancel_btn,
    } = render_picker_modal_shell(
        frame,
        area,
        PickerShellSpec {
            size: (54, modal_height),
            title: labels.title,
            lines,
            bindings: &bindings,
        },
        theme,
    );

    ThemePickerLayout {
        modal,
        list,
        footer,
        cancel_btn,
    }
}

/// Builds a single `/theme` live-preview picker row with 4 color swatches (`● ● ● ●`).
#[must_use]
fn theme_picker_row_line(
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
