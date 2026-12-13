//! Shared `/theme` live-preview modal picker state, key reducer, and renderer (`● ● ● ●`).

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    list::{PickerPreset, PresetPickerState},
    modal::{PickerFooterLabels, PickerShellLayout, PickerShellSpec, render_picker_modal_shell},
};
use crate::{CommonKeymap, Theme, ThemePreset};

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
    /// Hit-rect of the cancel cue in the footer, or `None` when cancel/dismiss is unbound.
    pub cancel_btn: Option<Rect>,
}

/// Translates key-based [`ThemePickerLabels`] via `translate` and renders the `/theme` modal.
pub fn render_theme_picker_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: ThemePickerState,
    keys: (&ThemePickerLabels<'_>, impl Fn(&str) -> String),
    style: (&Theme, &CommonKeymap),
) -> ThemePickerLayout {
    let (key_labels, tr) = keys;
    let (title, current, preview, apply, cancel) = (
        tr(key_labels.title),
        tr(key_labels.current),
        tr(key_labels.preview),
        tr(key_labels.apply),
        tr(key_labels.cancel),
    );
    let labels = ThemePickerLabels {
        title: &title,
        current: &current,
        preview: &preview,
        apply: &apply,
        cancel: &cancel,
    };
    render_theme_picker_modal(frame, area, picker, &labels, style)
}

/// Renders the canonical `/theme` live-preview picker modal shared across all `kerm` apps.
pub fn render_theme_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: ThemePickerState,
    labels: &ThemePickerLabels<'_>,
    (theme, common): (&Theme, &CommonKeymap),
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
            footer: PickerFooterLabels {
                navigate: labels.preview,
                confirm: labels.apply,
                cancel: labels.cancel,
            },
        },
        (theme, common),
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

#[cfg(test)]
mod tests {
    use super::{
        ThemePickerLabels, ThemePickerLayout, ThemePickerState, render_theme_picker_modal,
    };
    use crate::{
        Theme, ThemePreset,
        components::modal::tests::{
            assert_picker_footer_overrides_and_unbinding, render_modal_test,
        },
        keymap::{CommonKeymap, KeymapPreset},
    };

    const LABELS: ThemePickerLabels<'static> = ThemePickerLabels {
        title: "Choose theme",
        current: "current",
        preview: "Preview",
        apply: "Apply",
        cancel: "Cancel",
    };

    fn render_theme_with_keymap(
        common: &CommonKeymap,
    ) -> Result<(String, ThemePickerLayout, Option<String>), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::default());
        let picker = ThemePickerState::open(ThemePreset::default());
        render_modal_test(|frame, area| {
            let layout = render_theme_picker_modal(frame, area, picker, &LABELS, (&theme, common));
            (layout, layout.cancel_btn)
        })
    }

    #[test]
    fn theme_picker_footer_renders_default_and_vim_presets() -> Result<(), std::convert::Infallible>
    {
        let default = CommonKeymap::from_preset(KeymapPreset::Default);
        let (rendered, layout, cancel_slice) = render_theme_with_keymap(&default)?;
        assert!(rendered.contains("[Tab/↑↓] Preview"));
        assert!(rendered.contains("[↵] Apply"));
        assert!(layout.cancel_btn.is_some());
        assert_eq!(cancel_slice.as_deref(), Some("[Esc] Cancel"));

        let vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        let (vim_rendered, _, _) = render_theme_with_keymap(&vim)?;
        assert!(vim_rendered.contains("[Tab/k/j] Preview"));
        Ok(())
    }

    #[test]
    fn theme_picker_footer_reflects_custom_overrides_and_unbinding()
    -> Result<(), std::convert::Infallible> {
        assert_picker_footer_overrides_and_unbinding("Preview", "Apply", "Cancel", |common| {
            let (rendered, layout, cancel_slice) = render_theme_with_keymap(common)?;
            assert_eq!(layout.cancel_btn.is_some(), cancel_slice.is_some());
            Ok((rendered, cancel_slice))
        })
    }
}
