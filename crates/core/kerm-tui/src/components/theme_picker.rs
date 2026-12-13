//! Shared `/theme` live-preview modal picker state, key reducer, and renderer (`● ● ● ●`).

use crossterm::event::KeyEvent;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    list::{ListPickerAction, handle_list_picker_key, list_window, wrap_index},
    modal::{PickerFooterLabels, PickerShellLayout, PickerShellSpec, render_picker_modal_shell},
};
use crate::{
    CommonGlobalAction, CommonKeymap, CommonNavAction, DispatchOutcome, Keymap, Theme, ThemeEntry,
    ThemeRegistry, truncate_to_width,
};

/// Maximum display width for a theme name column inside the picker modal.
const THEME_NAME_COL_WIDTH: usize = 14;

/// Live-preview `/theme` modal state shared across all `kerm` TUI applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePickerState {
    /// Theme active before opening the picker (restored on cancel).
    pub original: String,
    /// Highlighted row index into [`ThemeRegistry::entries`].
    pub selected: usize,
}

impl ThemePickerState {
    /// Creates a picker initialized at `current` inside `registry`.
    #[must_use]
    pub fn open(current: &str, registry: &ThemeRegistry) -> Self {
        let selected = registry
            .entries()
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(current.trim()))
            .unwrap_or(0);
        Self {
            original: current.to_owned(),
            selected,
        }
    }

    /// Moves selection by `delta` (wrapping around) and returns the newly highlighted theme name.
    pub fn move_by(&mut self, delta: isize, registry: &ThemeRegistry) -> Option<String> {
        let entries = registry.entries();
        let idx = wrap_index(self.selected, delta, entries.len())?;
        let entry = entries.get(idx)?;
        self.selected = idx;
        Some(entry.name.clone())
    }

    /// Returns the currently highlighted theme name (falling back to `original`).
    #[must_use]
    pub fn current_selection(&self, registry: &ThemeRegistry) -> String {
        registry
            .entries()
            .get(self.selected)
            .map_or_else(|| self.original.clone(), |entry| entry.name.clone())
    }

    /// Processes a keyboard event using `[common.nav]` and a pre-dispatched `[common.global]`
    /// outcome.
    pub fn handle_key(
        &mut self,
        nav: &mut Keymap<CommonNavAction>,
        global: &DispatchOutcome<CommonGlobalAction>,
        key: KeyEvent,
        registry: &ThemeRegistry,
    ) -> ThemePickerOutcome {
        match handle_list_picker_key(nav, global, key) {
            ListPickerAction::Cancel => ThemePickerOutcome::Cancel(self.original.clone()),
            ListPickerAction::Confirm => {
                ThemePickerOutcome::Apply(self.current_selection(registry))
            }
            ListPickerAction::Move(delta) => self
                .move_by(delta, registry)
                .map_or(ThemePickerOutcome::Unhandled, ThemePickerOutcome::Preview),
            ListPickerAction::QueryChanged | ListPickerAction::Unhandled => {
                ThemePickerOutcome::Unhandled
            }
        }
    }
}

/// Action outcome produced by [`ThemePickerState::handle_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemePickerOutcome {
    /// Highlight moved; caller should preview this theme live without persisting.
    Preview(String),
    /// User confirmed; caller should apply, close modal, and persist this theme.
    Apply(String),
    /// User canceled; caller should restore this original theme and close modal.
    Cancel(String),
    /// Key was not handled by the picker.
    Unhandled,
}

/// Localized labels passed into [`render_theme_picker_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct ThemePickerLabels<'a> {
    /// Modal title (e.g. `"Choose theme"`).
    pub title: &'a str,
    /// Tag shown next to the active theme (e.g. `"current"`).
    pub current: &'a str,
    /// Tag shown next to custom `.toml` themes (e.g. `"custom"`).
    pub custom: &'a str,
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
    /// Theme rows list bounds (1 row per visible [`ThemeRegistry::entries`] slice item).
    pub list: Rect,
    /// Index of the first visible entry in [`Self::list`] (used with [`crate::hit_list_row`]).
    pub offset: usize,
    /// Footer help-bar bounds.
    pub footer: Rect,
    /// Hit-rect of the cancel cue in the footer, or `None` when cancel/dismiss is unbound.
    pub cancel_btn: Option<Rect>,
}

/// Translates key-based [`ThemePickerLabels`] via `translate` and renders the `/theme` modal.
pub fn render_theme_picker_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: (&ThemePickerState, &ThemeRegistry),
    keys: (&ThemePickerLabels<'_>, impl Fn(&str) -> String),
    style: (&Theme, &CommonKeymap),
) -> ThemePickerLayout {
    let (key_labels, tr) = keys;
    let (title, current, custom, preview, apply, cancel) = (
        tr(key_labels.title),
        tr(key_labels.current),
        tr(key_labels.custom),
        tr(key_labels.preview),
        tr(key_labels.apply),
        tr(key_labels.cancel),
    );
    let labels = ThemePickerLabels {
        title: &title,
        current: &current,
        custom: &custom,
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
    (picker, registry): (&ThemePickerState, &ThemeRegistry),
    labels: &ThemePickerLabels<'_>,
    (theme, common): (&Theme, &CommonKeymap),
) -> ThemePickerLayout {
    let entries = registry.entries();
    let max_visible = usize::from(area.height.saturating_sub(10).clamp(4, 12));
    let visible = entries.len().min(max_visible).max(1);
    let (start, end) = list_window(picker.selected, entries.len(), visible);
    let modal_height = u16::try_from(visible.saturating_add(5)).unwrap_or(9);

    let lines: Vec<Line<'static>> = entries[start..end]
        .iter()
        .enumerate()
        .map(|(rel_idx, entry)| {
            let abs_idx = start + rel_idx;
            theme_picker_row_line(
                entry,
                abs_idx == picker.selected,
                entry.name.eq_ignore_ascii_case(&picker.original),
                labels,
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
            size: (56, modal_height),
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
        offset: start,
        footer,
        cancel_btn,
    }
}

/// Builds a single `/theme` live-preview picker row with 4 color swatches (`● ● ● ●`).
#[must_use]
fn theme_picker_row_line(
    entry: &ThemeEntry,
    selected: bool,
    is_original: bool,
    labels: &ThemePickerLabels<'_>,
    active_theme: &Theme,
) -> Line<'static> {
    let swatch = if active_theme.monochrome {
        Theme::monochrome()
    } else {
        entry.theme
    };
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        active_theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(active_theme.text)
    };
    let truncated = truncate_to_width(&entry.name, THEME_NAME_COL_WIDTH);
    let pad = THEME_NAME_COL_WIDTH.saturating_sub(Span::raw(&truncated).width());

    let mut spans = vec![
        Span::styled(
            format!("{marker}{truncated}{}", " ".repeat(pad)),
            name_style,
        ),
        Span::raw("  "),
        Span::styled("● ", Style::default().fg(swatch.accent)),
        Span::styled("● ", Style::default().fg(swatch.accent_secondary)),
        Span::styled("● ", Style::default().fg(swatch.badge_unread)),
        Span::styled("●", Style::default().fg(swatch.badge_mention)),
    ];
    if entry.is_custom {
        spans.push(Span::styled(
            format!("  ({})", labels.custom),
            Style::default().fg(active_theme.text_muted),
        ));
    }
    if is_original {
        spans.push(Span::styled(
            format!("  ({})", labels.current),
            Style::default().fg(active_theme.text_muted),
        ));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ratatui::layout::Position;

    use super::{
        ThemePickerLabels, ThemePickerLayout, ThemePickerState, render_theme_picker_modal,
    };
    use crate::{
        Theme, ThemePreset, ThemeRegistry,
        components::modal::tests::{
            assert_picker_footer_overrides_and_unbinding, render_modal_test,
        },
        hit_list_row,
        keymap::{CommonKeymap, KeymapPreset},
    };

    const LABELS_EN: ThemePickerLabels<'static> = ThemePickerLabels {
        title: "Choose theme",
        current: "current",
        custom: "custom",
        preview: "Preview",
        apply: "Apply",
        cancel: "Cancel",
    };

    const LABELS_FR: ThemePickerLabels<'static> = ThemePickerLabels {
        title: "Choisir un thème",
        current: "actuel",
        custom: "perso",
        preview: "Aperçu",
        apply: "Appliquer",
        cancel: "Annuler",
    };

    fn render_theme_with_keymap(
        common: &CommonKeymap,
    ) -> Result<(String, ThemePickerLayout, Option<String>), std::convert::Infallible> {
        let registry = ThemeRegistry::builtin();
        let theme = Theme::from_preset(ThemePreset::default());
        let picker = ThemePickerState::open("charm", &registry);
        render_modal_test(|frame, area| {
            let layout = render_theme_picker_modal(
                frame,
                area,
                (&picker, &registry),
                &LABELS_EN,
                (&theme, common),
            );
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

    #[test]
    fn scrollable_picker_handles_many_custom_themes_at_80x24_in_en_and_fr()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-tui-picker-scroll-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        for idx in 1..=16 {
            let name = format!("custom-{idx:02}-super-long-name");
            fs::write(dir.join(format!("{name}.toml")), "accent = \"#ff9900\"\n")?;
        }
        let registry = ThemeRegistry::load_from_dir(&dir);
        assert_eq!(registry.entries().len(), 20);

        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let theme = Theme::from_preset(ThemePreset::Charm);
        let mut picker = ThemePickerState::open("custom-16-super-long-name", &registry);
        assert_eq!(picker.selected, 19);

        for (labels, expected_custom, expected_current) in [
            (&LABELS_EN, "(custom)", "(current)"),
            (&LABELS_FR, "(perso)", "(actuel)"),
        ] {
            let (rendered, layout, _) = render_modal_test(|frame, area| {
                let layout = render_theme_picker_modal(
                    frame,
                    area,
                    (&picker, &registry),
                    labels,
                    (&theme, &common),
                );
                (layout, layout.cancel_btn)
            })?;
            assert!(layout.modal.height <= 24);
            assert!(layout.modal.width <= 80);
            assert!(layout.offset > 0, "selection at end must scroll window");
            assert!(rendered.contains(expected_custom));
            assert!(rendered.contains(expected_current));

            // Hit-testing the last visible row resolves to index 19.
            let last_row_y = layout.list.y + layout.list.height - 1;
            let hit = hit_list_row(
                layout.list,
                layout.offset,
                registry.entries().len(),
                Position::new(layout.list.x + 1, last_row_y),
            );
            assert_eq!(hit, Some(19));
        }

        // Wrapping forward from last entry returns to index 0 ("charm").
        assert_eq!(picker.move_by(1, &registry).as_deref(), Some("charm"));
        assert_eq!(picker.selected, 0);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
