//! Shared `/keymap` preset picker modal state, key reducer, and renderer.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    CommonKeymap, Theme,
    components::{
        list::{PickerPreset, PresetPickerState},
        modal::{
            PickerFooterLabels, PickerShellLayout, PickerShellSpec, render_picker_modal_shell,
        },
    },
    keymap::KeymapPreset,
};

/// `/keymap` preset picker modal state shared across all `kerm` TUI applications.
pub type KeymapPickerState = PresetPickerState<KeymapPreset>;

/// Action outcome produced by [`KeymapPickerState::handle_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeymapPickerOutcome {
    /// Highlight moved to a different preset row.
    Moved(KeymapPreset),
    /// User confirmed; caller should apply, close modal, and persist this preset.
    Apply(KeymapPreset),
    /// User canceled; caller should close modal and keep the original preset.
    Cancel(KeymapPreset),
    /// Key was not handled by the picker.
    Unhandled,
}

impl PickerPreset for KeymapPreset {
    const ALL: &'static [Self] = Self::ALL;
    type Outcome = KeymapPickerOutcome;

    fn outcome_moved(item: Self) -> Self::Outcome {
        KeymapPickerOutcome::Moved(item)
    }

    fn outcome_apply(item: Self) -> Self::Outcome {
        KeymapPickerOutcome::Apply(item)
    }

    fn outcome_cancel(original: Self) -> Self::Outcome {
        KeymapPickerOutcome::Cancel(original)
    }

    fn outcome_unhandled() -> Self::Outcome {
        KeymapPickerOutcome::Unhandled
    }
}

/// Localized labels passed into [`render_keymap_picker_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct KeymapPickerLabels<'a> {
    /// Modal title (e.g. `"Choose keymap"`).
    pub title: &'a str,
    /// Tag shown next to the active preset (e.g. `"current"`).
    pub current: &'a str,
    /// Short descriptions matching [`KeymapPreset::ALL`] order (`default`, `vim`, `vscode`).
    pub descriptions: [&'a str; 3],
    /// Footer label for row navigation.
    pub select: &'a str,
    /// Footer label for applying the preset.
    pub apply: &'a str,
    /// Footer label for canceling.
    pub cancel: &'a str,
}

/// Recorded hit-test rectangles returned by [`render_keymap_picker_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeymapPickerLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Preset rows list bounds (1 row per [`KeymapPreset::ALL`] entry).
    pub list: Rect,
    /// Footer help-bar bounds.
    pub footer: Rect,
    /// Hit-rect of the cancel cue in the footer, or `None` when cancel/dismiss is unbound.
    pub cancel_btn: Option<Rect>,
}

const KEYMAP_MODAL_MAX_WIDTH: u16 = 72;
const KEYMAP_MODAL_CHROME_WIDTH: u16 = 6; // 2 borders + 2 left/right inner padding
const KEYMAP_ROW_PREFIX_WIDTH: usize = 13; // 2 marker + 9 preset name + 2 gap

/// Renders the canonical `/keymap` preset picker modal shared across all `kerm` apps.
pub fn render_keymap_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: KeymapPickerState,
    labels: &KeymapPickerLabels<'_>,
    (theme, common): (&Theme, &CommonKeymap),
) -> KeymapPickerLayout {
    let modal_width = area.width.min(KEYMAP_MODAL_MAX_WIDTH);
    let inner_width = usize::from(modal_width.saturating_sub(KEYMAP_MODAL_CHROME_WIDTH));
    let modal_height = u16::try_from(KeymapPreset::ALL.len().saturating_add(6)).unwrap_or(9);
    let lines: Vec<Line<'static>> = KeymapPreset::ALL
        .iter()
        .enumerate()
        .map(|(idx, &preset)| {
            let desc = labels.descriptions.get(idx).copied().unwrap_or("");
            keymap_picker_row_line(
                preset,
                desc,
                idx == picker.selected,
                preset == picker.original,
                (labels.current, inner_width, theme),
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
            size: (modal_width, modal_height),
            title: labels.title,
            lines,
            footer: PickerFooterLabels {
                navigate: labels.select,
                confirm: labels.apply,
                cancel: labels.cancel,
            },
        },
        (theme, common),
    );

    KeymapPickerLayout {
        modal,
        list,
        footer,
        cancel_btn,
    }
}

fn keymap_picker_row_line(
    preset: KeymapPreset,
    description: &str,
    selected: bool,
    is_original: bool,
    (current_label, inner_width, theme): (&str, usize, &Theme),
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let muted = Style::default().fg(theme.text_muted);

    let suffix = is_original.then(|| format!("  ({current_label})"));
    let suffix_width = suffix.as_deref().map_or(0, |s| Span::raw(s).width());
    let max_desc_width = inner_width.saturating_sub(KEYMAP_ROW_PREFIX_WIDTH + suffix_width);
    let trimmed_desc = crate::truncate_to_width(description, max_desc_width);

    let mut spans = vec![
        Span::styled(format!("{marker}{:<9}", preset.display_name()), name_style),
        Span::raw("  "),
        Span::styled(trimmed_desc, muted),
    ];
    if let Some(tag) = suffix {
        spans.push(Span::styled(tag, muted));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{
        KeymapPickerLabels, KeymapPickerOutcome, KeymapPickerState, render_keymap_picker_modal,
    };
    use crate::{
        Theme, ThemePreset,
        components::modal::tests::{
            assert_picker_footer_overrides_and_unbinding, render_modal_test,
        },
        keymap::{CommonKeymap, KeymapPreset},
    };

    #[test]
    fn keymap_picker_navigates_applies_and_cancels() {
        let mut picker = KeymapPickerState::open(KeymapPreset::Default);
        assert_eq!(picker.selected, 0);
        assert_eq!(picker.current_selection(), KeymapPreset::Default);

        let mut common = CommonKeymap::from_preset(KeymapPreset::Vim);
        let j = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let j_global = common.global.dispatch(j);
        assert_eq!(
            picker.handle_key(&mut common.nav, &j_global, j),
            KeymapPickerOutcome::Moved(KeymapPreset::Vim)
        );
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let enter_global = common.global.dispatch(enter);
        assert_eq!(
            picker.handle_key(&mut common.nav, &enter_global, enter),
            KeymapPickerOutcome::Apply(KeymapPreset::Vim)
        );
        let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let esc_global = common.global.dispatch(esc);
        assert_eq!(
            picker.handle_key(&mut common.nav, &esc_global, esc),
            KeymapPickerOutcome::Cancel(KeymapPreset::Default)
        );
    }

    #[test]
    fn render_keymap_picker_modal_produces_non_empty_layout() -> Result<(), std::convert::Infallible>
    {
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let (rendered, layout, cancel_slice) =
            render_picker_with_keymap(KeymapPreset::Vim, &default_labels(), &common)?;
        assert!(layout.list.height >= 3);
        assert!(layout.cancel_btn.is_some());
        assert!(rendered.contains("[Tab/↑↓] select"));
        assert!(rendered.contains("[↵] apply"));
        assert_eq!(cancel_slice.as_deref(), Some("[Esc] cancel"));
        Ok(())
    }

    #[test]
    fn render_keymap_picker_modal_reflects_custom_overrides_and_unbinding()
    -> Result<(), std::convert::Infallible> {
        let labels = default_labels();
        assert_picker_footer_overrides_and_unbinding("select", "apply", "cancel", |common| {
            let (rendered, layout, cancel_slice) =
                render_picker_with_keymap(KeymapPreset::Default, &labels, common)?;
            assert_eq!(layout.cancel_btn.is_some(), cancel_slice.is_some());
            Ok((rendered, cancel_slice))
        })
    }

    fn default_labels() -> KeymapPickerLabels<'static> {
        KeymapPickerLabels {
            title: "Choose keymap",
            current: "current",
            descriptions: ["Balanced defaults", "Vim motions", "VS Code / arrows"],
            select: "select",
            apply: "apply",
            cancel: "cancel",
        }
    }

    fn render_picker_with_keymap(
        preset: KeymapPreset,
        labels: &KeymapPickerLabels<'_>,
        common: &CommonKeymap,
    ) -> Result<(String, super::KeymapPickerLayout, Option<String>), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::default());
        let picker = KeymapPickerState::open(preset);
        render_modal_test(|frame, area| {
            let layout = render_keymap_picker_modal(frame, area, picker, labels, (&theme, common));
            (layout, layout.cancel_btn)
        })
    }

    #[test]
    fn render_keymap_picker_modal_never_clips_current_tag_at_80x24_en_and_fr()
    -> Result<(), std::convert::Infallible> {
        let en = KeymapPickerLabels {
            title: "Keymap",
            current: "current",
            descriptions: [
                "Arrows + Vim j/k, meet controls (m/v/h/l)",
                "Vim motions (g g / G / Ctrl+U/D), meet controls with extra long description",
                "Arrows, F1 help, Home/End, Ctrl+Q",
            ],
            select: "Select",
            apply: "Apply",
            cancel: "Cancel",
        };
        let fr = KeymapPickerLabels {
            title: "Raccourcis",
            current: "actuel",
            descriptions: [
                "Flèches + Vim j/k, contrôles salle (m/v/h/l)",
                "Mouvements Vim (g g / G / Ctrl+U/D), contrôles salle",
                "Flèches, F1 aide, Début/Fin, Ctrl+Q",
            ],
            select: "Choisir",
            apply: "Appliquer",
            cancel: "Annuler",
        };
        let common = CommonKeymap::from_preset(KeymapPreset::Vim);

        for (labels, expected_tag) in [(&en, "(current)"), (&fr, "(actuel)")] {
            let (rendered, _, _) = render_picker_with_keymap(KeymapPreset::Vim, labels, &common)?;
            assert!(
                rendered.contains(expected_tag),
                "expected {expected_tag} to remain visible without clipping at 80x24:\n{rendered}"
            );
        }
        Ok(())
    }
}
