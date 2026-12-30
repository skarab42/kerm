//! Shared `/theme` live-preview modal picker state, key reducer, and renderer (`● ● ● ●`).

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    list::{
        NamedPickerRegistry, NamedPickerState, map_visible_named_rows, scrollable_picker_window,
    },
    modal::{PickerFooterLabels, PickerShellLayout, PickerShellSpec, render_picker_modal_shell},
};
use crate::{CommonKeymap, CommonModalAction, Theme, ThemeEntry, ThemeRegistry, truncate_to_width};

/// Maximum display width for a theme name column inside the picker modal.
const THEME_NAME_COL_WIDTH: usize = 18;

/// Outer width of the `/theme` modal (`6` cols frame/padding + `60` inner cols, fitting
/// an 18-col name, 4 swatches, polarity, custom, and current tags in EN/FR without clipping).
const THEME_PICKER_MODAL_WIDTH: u16 = 66;

/// Live-preview `/theme` modal state shared across all `kerm` TUI applications.
pub type ThemePickerState = NamedPickerState<ThemeRegistry>;

impl NamedPickerRegistry for ThemeRegistry {
    type Outcome = ThemePickerOutcome;

    fn entry_count(&self) -> usize {
        self.entries().len()
    }

    fn entry_name_at(&self, idx: usize) -> Option<&str> {
        self.entries().get(idx).map(|e| e.name.as_str())
    }

    fn outcome_moved(name: String) -> Self::Outcome {
        ThemePickerOutcome::Preview(name)
    }

    fn outcome_apply(name: String) -> Self::Outcome {
        ThemePickerOutcome::Apply(name)
    }

    fn outcome_cancel(original: String) -> Self::Outcome {
        ThemePickerOutcome::Cancel(original)
    }

    fn outcome_unhandled() -> Self::Outcome {
        ThemePickerOutcome::Unhandled
    }

    fn outcome_modal_action(action: CommonModalAction) -> Option<Self::Outcome> {
        (action == CommonModalAction::ToggleAutoTheme).then_some(ThemePickerOutcome::ToggleAuto)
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
    /// User pressed `a` to toggle automatic light/dark color-scheme switching.
    ToggleAuto,
    /// Key was not handled by the picker.
    Unhandled,
}

/// Localized labels passed into [`render_theme_picker_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct ThemePickerLabels<'a> {
    /// Modal title (e.g. `"Choose theme"`).
    pub title: &'a str,
    /// Tag shown next to dark-polarity themes (e.g. `"dark"`).
    pub dark: &'a str,
    /// Tag shown next to light-polarity themes (e.g. `"light"`).
    pub light: &'a str,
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
    /// Footer cue label when automatic light/dark switching is enabled (e.g. `"Auto: on"`).
    pub auto_on: &'a str,
    /// Footer cue label when automatic light/dark switching is disabled (e.g. `"Auto: off"`).
    pub auto_off: &'a str,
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
    picker: (&ThemePickerState, &ThemeRegistry, bool),
    keys: (&ThemePickerLabels<'_>, impl Fn(&str) -> String),
    style: (&Theme, &CommonKeymap),
) -> ThemePickerLayout {
    let (key_labels, tr) = keys;
    let (title, dark, light, current, custom, preview, apply, cancel, auto_on, auto_off) = (
        tr(key_labels.title),
        tr(key_labels.dark),
        tr(key_labels.light),
        tr(key_labels.current),
        tr(key_labels.custom),
        tr(key_labels.preview),
        tr(key_labels.apply),
        tr(key_labels.cancel),
        tr(key_labels.auto_on),
        tr(key_labels.auto_off),
    );
    let labels = ThemePickerLabels {
        title: &title,
        dark: &dark,
        light: &light,
        current: &current,
        custom: &custom,
        preview: &preview,
        apply: &apply,
        cancel: &cancel,
        auto_on: &auto_on,
        auto_off: &auto_off,
    };
    render_theme_picker_modal(frame, area, picker, &labels, style)
}

/// Renders the canonical `/theme` live-preview picker modal shared across all `kerm` apps.
pub fn render_theme_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    (picker, registry, theme_auto): (&ThemePickerState, &ThemeRegistry, bool),
    labels: &ThemePickerLabels<'_>,
    (theme, common): (&Theme, &CommonKeymap),
) -> ThemePickerLayout {
    let entries = registry.entries();
    let chrome_rows = 5 + usize::from(theme.has_elevated_surface());
    let (start, end, modal_height) =
        scrollable_picker_window(picker.selected, entries.len(), area.height, chrome_rows);

    let lines: Vec<Line<'static>> = map_visible_named_rows(
        entries,
        (start, end),
        (picker.selected, &picker.original),
        |entry, selected, is_original| {
            theme_picker_row_line(entry, selected, is_original, labels, theme)
        },
    );

    let auto_label = if theme_auto {
        labels.auto_on
    } else {
        labels.auto_off
    };
    let toggle_auto_key = common.modal.primary_key(CommonModalAction::ToggleAutoTheme);
    let PickerShellLayout {
        modal,
        list,
        footer,
        cancel_btn,
    } = render_picker_modal_shell(
        frame,
        area,
        PickerShellSpec {
            size: (THEME_PICKER_MODAL_WIDTH, modal_height),
            title: labels.title,
            lines,
            footer: PickerFooterLabels {
                navigate: labels.preview,
                confirm: labels.apply,
                cancel: labels.cancel,
                extra: toggle_auto_key.as_deref().map(|key| (key, auto_label)),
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

    let polarity = if entry.palette.is_light {
        labels.light
    } else {
        labels.dark
    };
    let muted_style = Style::default().fg(active_theme.text_muted);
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
        Span::styled(format!("  ({polarity})"), muted_style),
    ];
    if entry.is_custom {
        spans.push(Span::styled(format!("  ({})", labels.custom), muted_style));
    }
    if is_original {
        spans.push(Span::styled(format!("  ({})", labels.current), muted_style));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ratatui::layout::Position;
    use termina::event::{KeyCode, KeyEvent, Modifiers};

    use super::{
        ThemePickerLabels, ThemePickerLayout, ThemePickerOutcome, ThemePickerState,
        render_theme_picker_modal,
    };
    use crate::{
        Theme, ThemePreset, ThemeRegistry,
        components::modal::tests::{
            assert_picker_footer_overrides_and_unbinding, render_modal_test,
        },
        hit_list_row,
        keymap::{ChordEventExt, CommonKeymap, KeymapPreset},
    };

    const LABELS_EN: ThemePickerLabels<'static> = ThemePickerLabels {
        title: "Choose theme",
        dark: "dark",
        light: "light",
        current: "current",
        custom: "custom",
        preview: "Preview",
        apply: "Apply",
        cancel: "Cancel",
        auto_on: "Auto: on",
        auto_off: "Auto: off",
    };

    const LABELS_FR: ThemePickerLabels<'static> = ThemePickerLabels {
        title: "Choisir un thème",
        dark: "sombre",
        light: "clair",
        current: "actuel",
        custom: "perso",
        preview: "Aperçu",
        apply: "Appliquer",
        cancel: "Annuler",
        auto_on: "Auto : oui",
        auto_off: "Auto : non",
    };

    fn render_theme_with_keymap(
        common: &CommonKeymap,
    ) -> Result<(String, ThemePickerLayout, Option<String>), std::convert::Infallible> {
        let registry = ThemeRegistry::builtin();
        let theme = Theme::from_preset(ThemePreset::default());
        let picker = ThemePickerState::open("kerm", &registry);
        render_modal_test(|frame, area| {
            let layout = render_theme_picker_modal(
                frame,
                area,
                (&picker, &registry, true),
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
        assert!(rendered.contains("Tab/↑↓ Preview"));
        assert!(rendered.contains("↵ Apply"));
        assert!(layout.cancel_btn.is_some());
        assert_eq!(cancel_slice.as_deref(), Some("Esc Cancel"));

        let vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        let (vim_rendered, _, _) = render_theme_with_keymap(&vim)?;
        assert!(vim_rendered.contains("Tab/k/j Preview"));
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
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        for idx in 1..=16 {
            let name = format!("custom-{idx:02}-super-long-name");
            fs::write(dir.join(format!("{name}.toml")), "accent = \"#ff9900\"\n")?;
        }
        let registry = ThemeRegistry::load_from_dir(dir);
        let expected_len = ThemePreset::ALL.len() + 16;
        let last_idx = expected_len - 1;
        assert_eq!(registry.entries().len(), expected_len);

        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let mut picker = ThemePickerState::open("custom-16-super-long-name", &registry);
        assert_eq!(picker.selected, last_idx);

        for (labels, expected_polarity, expected_custom, expected_current) in [
            (&LABELS_EN, "(dark)", "(custom)", "(current)"),
            (&LABELS_FR, "(sombre)", "(perso)", "(actuel)"),
        ] {
            let (rendered, layout, _) = render_modal_test(|frame, area| {
                let layout = render_theme_picker_modal(
                    frame,
                    area,
                    (&picker, &registry, true),
                    labels,
                    (&theme, &common),
                );
                (layout, layout.cancel_btn)
            })?;
            assert!(layout.modal.height <= 24);
            assert!(layout.modal.width <= 80);
            assert!(layout.offset > 0, "selection at end must scroll window");
            assert!(rendered.contains(expected_polarity));
            assert!(rendered.contains(expected_custom));
            assert!(rendered.contains(expected_current));

            // Hit-testing the last visible row resolves to the last entry index.
            let last_row_y = layout.list.y + layout.list.height - 1;
            let hit = hit_list_row(
                layout.list,
                layout.offset,
                registry.entries().len(),
                Position::new(layout.list.x + 1, last_row_y),
            );
            assert_eq!(hit, Some(last_idx));
        }

        // Wrapping forward from last entry returns to index 0 ("kerm").
        assert_eq!(picker.move_by(1, &registry).as_deref(), Some("kerm"));
        assert_eq!(picker.selected, 0);

        Ok(())
    }

    #[test]
    fn theme_picker_shows_untruncated_16_char_names_and_polarity_tags_in_en_and_fr()
    -> Result<(), std::convert::Infallible> {
        let registry = ThemeRegistry::builtin();
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let theme = Theme::from_preset(ThemePreset::Kerm);

        for (target, expected_en, expected_fr) in [
            ("catppuccin-mocha", "(dark)", "(sombre)"),
            ("catppuccin-latte", "(light)", "(clair)"),
        ] {
            let picker = ThemePickerState::open(target, &registry);
            for (labels, expected_tag) in [(&LABELS_EN, expected_en), (&LABELS_FR, expected_fr)] {
                let (rendered, layout, _) = render_modal_test(|frame, area| {
                    let layout = render_theme_picker_modal(
                        frame,
                        area,
                        (&picker, &registry, true),
                        labels,
                        (&theme, &common),
                    );
                    (layout, layout.cancel_btn)
                })?;
                assert!(layout.modal.width <= 80 && layout.modal.height <= 24);
                let expected_row = format!("▸ {target}    ● ● ● ●  {expected_tag}");
                assert!(
                    rendered.contains(&expected_row),
                    "expected untruncated row {expected_row:?} in:\n{rendered}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn theme_picker_worst_case_custom_row_fits_without_clipping_in_en_and_fr()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        fs::write(
            tmp.path().join("my-custom-theme.toml"),
            "is_light = true\naccent = \"#0055cc\"\n",
        )?;
        let registry = ThemeRegistry::load_from_dir(tmp.path());
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let custom_picker = ThemePickerState::open("my-custom-theme", &registry);

        for (labels, expected_row) in [
            (
                &LABELS_EN,
                "▸ my-custom-theme     ● ● ● ●  (light)  (custom)  (current)",
            ),
            (
                &LABELS_FR,
                "▸ my-custom-theme     ● ● ● ●  (clair)  (perso)  (actuel)",
            ),
        ] {
            let (rendered, layout, _) = render_modal_test(|frame, area| {
                let layout = render_theme_picker_modal(
                    frame,
                    area,
                    (&custom_picker, &registry, true),
                    labels,
                    (&theme, &common),
                );
                (layout, layout.cancel_btn)
            })?;
            assert!(layout.modal.width <= 80 && layout.modal.height <= 24);
            assert!(
                rendered.contains(expected_row),
                "expected untruncated custom row {expected_row:?} in:\n{rendered}"
            );
        }
        Ok(())
    }

    #[test]
    fn theme_picker_scrolls_across_all_14_builtins_at_80x24() -> Result<(), std::convert::Infallible>
    {
        let registry = ThemeRegistry::builtin();
        assert_eq!(registry.entries().len(), 14);
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let mut picker = ThemePickerState::open("kerm", &registry);

        for idx in 0..registry.entries().len() {
            let entry = &registry.entries()[idx];
            let (rendered, layout, _) = render_modal_test(|frame, area| {
                let layout = render_theme_picker_modal(
                    frame,
                    area,
                    (&picker, &registry, true),
                    &LABELS_EN,
                    (&theme, &common),
                );
                (layout, layout.cancel_btn)
            })?;
            assert!(layout.modal.width <= 80 && layout.modal.height <= 24);
            let polarity = if entry.palette.is_light {
                "(light)"
            } else {
                "(dark)"
            };
            assert!(
                rendered.contains(&format!("▸ {}", entry.name)),
                "missing selected entry {} at index {idx}:\n{rendered}",
                entry.name
            );
            assert!(
                rendered.contains(polarity),
                "missing polarity {polarity} for {}:\n{rendered}",
                entry.name
            );
            let _ = picker.move_by(1, &registry);
        }
        assert_eq!(picker.selected, 0);
        Ok(())
    }

    #[test]
    fn theme_picker_renders_cleanly_in_no_color_mode() -> Result<(), std::convert::Infallible> {
        use ratatui::{Terminal, backend::TestBackend, style::Color};

        let registry = ThemeRegistry::builtin();
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let mono = Theme::monochrome();
        let picker = ThemePickerState::open("catppuccin-latte", &registry);

        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let mut layout = None;
        terminal.draw(|frame| {
            layout = Some(render_theme_picker_modal(
                frame,
                frame.area(),
                (&picker, &registry, true),
                &LABELS_EN,
                (&mono, &common),
            ));
        })?;
        let layout = layout.unwrap_or_else(|| unreachable!("draw closure always runs"));
        let buf = terminal.backend().buffer();
        assert_eq!(buf[(layout.modal.x, layout.modal.y)].symbol(), "╭");
        for cell in buf.content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        let rendered: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("▸ catppuccin-latte    ● ● ● ●  (light)  (current)"));
        assert!(rendered.contains("a Auto: on"));
        Ok(())
    }

    #[test]
    fn theme_picker_renders_auto_on_and_off_in_en_and_fr_within_66_cols_at_80x24()
    -> Result<(), std::convert::Infallible> {
        let registry = ThemeRegistry::builtin();
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let picker = ThemePickerState::open("kerm", &registry);

        for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
            let common = CommonKeymap::from_preset(preset);
            for (labels, auto, expected_cue) in [
                (&LABELS_EN, true, "a Auto: on"),
                (&LABELS_EN, false, "a Auto: off"),
                (&LABELS_FR, true, "a Auto : oui"),
                (&LABELS_FR, false, "a Auto : non"),
            ] {
                let (rendered, layout, cancel_slice) = render_modal_test(|frame, area| {
                    let layout = render_theme_picker_modal(
                        frame,
                        area,
                        (&picker, &registry, auto),
                        labels,
                        (&theme, &common),
                    );
                    (layout, layout.cancel_btn)
                })?;
                assert_eq!(layout.modal.width, 66);
                assert!(layout.modal.height <= 24);
                assert!(
                    rendered.contains(expected_cue),
                    "expected {expected_cue:?} in:\n{rendered}"
                );
                assert_eq!(
                    cancel_slice.as_deref(),
                    Some(format!("Esc {}", labels.cancel).as_str())
                );
            }
        }
        Ok(())
    }

    #[test]
    fn theme_picker_a_key_toggles_auto_without_conflicting_with_modifiers() {
        let registry = ThemeRegistry::builtin();
        let mut common = CommonKeymap::from_preset(KeymapPreset::Default);
        let mut picker = ThemePickerState::open("kerm", &registry);

        let global = |c: &mut CommonKeymap, k: KeyEvent| {
            c.chord
                .dispatch_key_layers_with(k, false, |seq| c.global.probe(seq))
        };
        let bare_a = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
        let g = global(&mut common, bare_a);
        assert_eq!(
            picker.handle_key(&mut common, &g, bare_a, &registry),
            ThemePickerOutcome::ToggleAuto
        );

        let upper_a = KeyEvent::new(KeyCode::Char('A'), Modifiers::SHIFT);
        let g = global(&mut common, upper_a);
        assert_eq!(
            picker.handle_key(&mut common, &g, upper_a, &registry),
            ThemePickerOutcome::ToggleAuto
        );

        let ctrl_a = KeyEvent::new(KeyCode::Char('a'), Modifiers::CONTROL);
        let g = global(&mut common, ctrl_a);
        assert_eq!(
            picker.handle_key(&mut common, &g, ctrl_a, &registry),
            ThemePickerOutcome::Unhandled
        );

        let alt_a = KeyEvent::new(KeyCode::Char('a'), Modifiers::ALT);
        let g = global(&mut common, alt_a);
        assert_eq!(
            picker.handle_key(&mut common, &g, alt_a, &registry),
            ThemePickerOutcome::Unhandled
        );
    }

    #[test]
    fn theme_picker_aborted_vim_g_chord_does_not_leak_to_toggle_auto() {
        let registry = ThemeRegistry::builtin();
        let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        let mut picker = ThemePickerState::open("kerm", &registry);

        let g_key = KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE);
        let global_g = vim
            .chord
            .dispatch_key_layers_with(g_key, false, |seq| vim.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut vim, &global_g, g_key, &registry),
            ThemePickerOutcome::Unhandled
        );
        assert!(vim.chord.is_pending());

        let a = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
        let global_a = vim
            .chord
            .dispatch_key_layers_with(a, false, |seq| vim.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut vim, &global_a, a, &registry),
            ThemePickerOutcome::Unhandled
        );
        assert!(!vim.chord.is_pending());

        // Subsequent bare `a` works normally.
        let global_a2 = vim
            .chord
            .dispatch_key_layers_with(a, false, |seq| vim.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut vim, &global_a2, a, &registry),
            ThemePickerOutcome::ToggleAuto
        );
    }

    #[test]
    fn theme_picker_toggle_auto_respects_custom_override_and_unbinding()
    -> Result<(), std::convert::Infallible> {
        let registry = ThemeRegistry::builtin();
        let mut picker = ThemePickerState::open("kerm", &registry);

        let custom_file =
            crate::KeymapFile::parse_toml("[common.modal]\ntoggle_auto_theme = \"t\"\n");
        let mut custom = CommonKeymap::load(KeymapPreset::Default, &custom_file);
        let bare_a = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
        let global_a = custom
            .chord
            .dispatch_key_layers_with(bare_a, false, |seq| custom.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut custom, &global_a, bare_a, &registry),
            ThemePickerOutcome::Unhandled
        );
        let bare_t = KeyEvent::new(KeyCode::Char('t'), Modifiers::NONE);
        let global_t = custom
            .chord
            .dispatch_key_layers_with(bare_t, false, |seq| custom.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut custom, &global_t, bare_t, &registry),
            ThemePickerOutcome::ToggleAuto
        );
        let (rendered, _, _) = render_theme_with_keymap(&custom)?;
        assert!(rendered.contains("t Auto: on"));
        assert!(!rendered.contains("a Auto: on"));

        let unbound_file =
            crate::KeymapFile::parse_toml("[common.modal]\ntoggle_auto_theme = []\n");
        let mut unbound = CommonKeymap::load(KeymapPreset::Default, &unbound_file);
        let global_u = unbound
            .chord
            .dispatch_key_layers_with(bare_a, false, |seq| unbound.global.probe(seq));
        assert_eq!(
            picker.handle_key(&mut unbound, &global_u, bare_a, &registry),
            ThemePickerOutcome::Unhandled
        );
        let (unbound_rendered, _, _) = render_theme_with_keymap(&unbound)?;
        assert!(!unbound_rendered.contains("Auto: on"));
        Ok(())
    }
}
