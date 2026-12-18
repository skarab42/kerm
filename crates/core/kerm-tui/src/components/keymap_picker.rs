//! Shared `/keymap` picker modal state, key reducer, and scrollable renderer
//! supporting both built-in presets and custom `.toml` keymaps.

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
use crate::{CommonKeymap, KeymapEntry, KeymapPreset, KeymapRegistry, Theme, truncate_to_width};

/// `/keymap` picker modal state shared across all `kerm` TUI applications.
pub type KeymapPickerState = NamedPickerState<KeymapRegistry>;

impl NamedPickerRegistry for KeymapRegistry {
    type Outcome = KeymapPickerOutcome;

    fn entry_count(&self) -> usize {
        self.entries().len()
    }

    fn entry_name_at(&self, idx: usize) -> Option<&str> {
        self.entries().get(idx).map(|e| e.name.as_str())
    }

    fn outcome_moved(name: String) -> Self::Outcome {
        KeymapPickerOutcome::Moved(name)
    }

    fn outcome_apply(name: String) -> Self::Outcome {
        KeymapPickerOutcome::Apply(name)
    }

    fn outcome_cancel(original: String) -> Self::Outcome {
        KeymapPickerOutcome::Cancel(original)
    }

    fn outcome_unhandled() -> Self::Outcome {
        KeymapPickerOutcome::Unhandled
    }
}

/// Action outcome produced by [`KeymapPickerState::handle_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeymapPickerOutcome {
    /// Highlight moved to a different keymap row.
    Moved(String),
    /// User confirmed; caller should apply, close modal, and persist this keymap.
    Apply(String),
    /// User canceled; caller should close modal and keep the original keymap.
    Cancel(String),
    /// Key was not handled by the picker.
    Unhandled,
}

/// Localized labels passed into [`render_keymap_picker_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct KeymapPickerLabels<'a> {
    /// Modal title (e.g. `"Choose keymap"`).
    pub title: &'a str,
    /// Tag shown next to the active keymap (e.g. `"current"`).
    pub current: &'a str,
    /// Tag shown for custom `.toml` keymaps (e.g. `"custom"`).
    pub custom: &'a str,
    /// Label for the base preset on custom keymaps (e.g. `"base"`).
    pub base: &'a str,
    /// Short descriptions matching [`KeymapPreset::ALL`] order (`default`, `vim`, `vscode`).
    pub descriptions: [&'a str; 3],
    /// Footer label for row navigation.
    pub select: &'a str,
    /// Footer label for applying the keymap.
    pub apply: &'a str,
    /// Footer label for canceling.
    pub cancel: &'a str,
}

/// Recorded hit-test rectangles returned by [`render_keymap_picker_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeymapPickerLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Keymap rows list bounds (1 row per visible [`KeymapRegistry::entries`] slice item).
    pub list: Rect,
    /// Index of the first visible entry in [`Self::list`] (used with [`crate::hit_list_row`]).
    pub offset: usize,
    /// Footer help-bar bounds.
    pub footer: Rect,
    /// Hit-rect of the cancel cue in the footer, or `None` when cancel/dismiss is unbound.
    pub cancel_btn: Option<Rect>,
}

const KEYMAP_MODAL_MAX_WIDTH: u16 = 72;
const KEYMAP_MODAL_CHROME_WIDTH: u16 = 6; // 2 borders + 2 left/right inner padding
const KEYMAP_NAME_COL_WIDTH: usize = 14;
const KEYMAP_ROW_PREFIX_WIDTH: usize = 2 + KEYMAP_NAME_COL_WIDTH + 2; // marker + name + gap

/// Translates key-based [`KeymapPickerLabels`] via `translate` and renders the `/keymap` modal.
pub fn render_keymap_picker_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: (&KeymapPickerState, &KeymapRegistry),
    keys: (&KeymapPickerLabels<'_>, impl Fn(&str) -> String),
    style: (&Theme, &CommonKeymap),
) -> KeymapPickerLayout {
    let (key_labels, tr) = keys;
    let (title, current, custom, base, select, apply, cancel) = (
        tr(key_labels.title),
        tr(key_labels.current),
        tr(key_labels.custom),
        tr(key_labels.base),
        tr(key_labels.select),
        tr(key_labels.apply),
        tr(key_labels.cancel),
    );
    let (desc_default, desc_vim, desc_vscode) = (
        tr(key_labels.descriptions[0]),
        tr(key_labels.descriptions[1]),
        tr(key_labels.descriptions[2]),
    );
    let labels = KeymapPickerLabels {
        title: &title,
        current: &current,
        custom: &custom,
        base: &base,
        descriptions: [&desc_default, &desc_vim, &desc_vscode],
        select: &select,
        apply: &apply,
        cancel: &cancel,
    };
    render_keymap_picker_modal(frame, area, picker, &labels, style)
}

/// Renders the canonical `/keymap` scrollable picker modal shared across all `kerm` apps.
pub fn render_keymap_picker_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    (picker, registry): (&KeymapPickerState, &KeymapRegistry),
    labels: &KeymapPickerLabels<'_>,
    (theme, common): (&Theme, &CommonKeymap),
) -> KeymapPickerLayout {
    let entries = registry.entries();
    let modal_width = area.width.min(KEYMAP_MODAL_MAX_WIDTH);
    let inner_width = usize::from(modal_width.saturating_sub(KEYMAP_MODAL_CHROME_WIDTH));
    let (start, end, modal_height) =
        scrollable_picker_window(picker.selected, entries.len(), area.height, 5);

    let lines: Vec<Line<'static>> = map_visible_named_rows(
        entries,
        (start, end),
        (picker.selected, &picker.original),
        |entry, selected, is_original| {
            keymap_picker_row_line(entry, selected, is_original, (labels, inner_width, theme))
        },
    );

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
        offset: start,
        footer,
        cancel_btn,
    }
}

fn entry_description(entry: &KeymapEntry, labels: &KeymapPickerLabels<'_>) -> String {
    if entry.is_custom {
        return format!(
            "{} · {}: {}",
            labels.custom,
            labels.base,
            entry.base.as_str()
        );
    }
    let idx = match entry.base {
        KeymapPreset::Default => 0,
        KeymapPreset::Vim => 1,
        KeymapPreset::Vscode => 2,
    };
    labels.descriptions[idx].to_owned()
}

fn keymap_picker_row_line(
    entry: &KeymapEntry,
    selected: bool,
    is_original: bool,
    (labels, inner_width, theme): (&KeymapPickerLabels<'_>, usize, &Theme),
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let muted = Style::default().fg(theme.text_muted);

    let truncated_name = truncate_to_width(&entry.display_name, KEYMAP_NAME_COL_WIDTH);
    let pad = KEYMAP_NAME_COL_WIDTH.saturating_sub(Span::raw(&truncated_name).width());

    let suffix = is_original.then(|| format!("  ({})", labels.current));
    let suffix_width = suffix.as_deref().map_or(0, |s| Span::raw(s).width());
    let max_desc_width = inner_width.saturating_sub(KEYMAP_ROW_PREFIX_WIDTH + suffix_width);
    let desc = entry_description(entry, labels);
    let trimmed_desc = truncate_to_width(&desc, max_desc_width);

    let mut spans = vec![
        Span::styled(
            format!("{marker}{truncated_name}{}", " ".repeat(pad)),
            name_style,
        ),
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
    use std::fs;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::Position;

    use super::{
        KeymapPickerLabels, KeymapPickerLayout, KeymapPickerOutcome, KeymapPickerState,
        render_keymap_picker_modal,
    };
    use crate::{
        Theme, ThemePreset,
        components::modal::tests::{
            assert_picker_footer_overrides_and_unbinding, render_modal_test,
        },
        hit_list_row,
        keymap::{CommonKeymap, KeymapPreset, KeymapRegistry},
    };

    fn default_labels() -> KeymapPickerLabels<'static> {
        KeymapPickerLabels {
            title: "Choose keymap",
            current: "current",
            custom: "custom",
            base: "base",
            descriptions: ["Balanced defaults", "Vim motions", "VS Code / arrows"],
            select: "select",
            apply: "apply",
            cancel: "cancel",
        }
    }

    fn render_picker_with_keymap(
        active: &str,
        registry: &KeymapRegistry,
        labels: &KeymapPickerLabels<'_>,
        common: &CommonKeymap,
    ) -> Result<(String, KeymapPickerLayout, Option<String>), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::default());
        let picker = KeymapPickerState::open(active, registry);
        render_modal_test(|frame, area| {
            let layout = render_keymap_picker_modal(
                frame,
                area,
                (&picker, registry),
                labels,
                (&theme, common),
            );
            (layout, layout.cancel_btn)
        })
    }

    #[test]
    fn keymap_picker_navigates_applies_and_cancels() {
        let registry = KeymapRegistry::built_in();
        let mut picker = KeymapPickerState::open("default", &registry);
        assert_eq!(picker.selected, 0);
        assert_eq!(picker.current_selection(&registry), "default");

        let mut common = CommonKeymap::from_preset(KeymapPreset::Vim);
        let j = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let j_global = common.global.dispatch(j);
        assert_eq!(
            picker.handle_key(&mut common.nav, &j_global, j, &registry),
            KeymapPickerOutcome::Moved("vim".to_owned())
        );
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let enter_global = common.global.dispatch(enter);
        assert_eq!(
            picker.handle_key(&mut common.nav, &enter_global, enter, &registry),
            KeymapPickerOutcome::Apply("vim".to_owned())
        );
        let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let esc_global = common.global.dispatch(esc);
        assert_eq!(
            picker.handle_key(&mut common.nav, &esc_global, esc, &registry),
            KeymapPickerOutcome::Cancel("default".to_owned())
        );
    }

    #[test]
    fn render_keymap_picker_modal_produces_non_empty_layout() -> Result<(), std::convert::Infallible>
    {
        let registry = KeymapRegistry::built_in();
        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let (rendered, layout, cancel_slice) =
            render_picker_with_keymap("vim", &registry, &default_labels(), &common)?;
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
        let registry = KeymapRegistry::built_in();
        let labels = default_labels();
        assert_picker_footer_overrides_and_unbinding("select", "apply", "cancel", |common| {
            let (rendered, layout, cancel_slice) =
                render_picker_with_keymap("default", &registry, &labels, common)?;
            assert_eq!(layout.cancel_btn.is_some(), cancel_slice.is_some());
            Ok((rendered, cancel_slice))
        })
    }

    #[test]
    fn render_keymap_picker_modal_handles_many_custom_keymaps_and_scrolls()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-tui-keymap-picker-scroll-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        for idx in 1..=14 {
            let name = format!("custom-{idx:02}");
            fs::write(dir.join(format!("{name}.toml")), "base = \"vim\"\n")?;
        }
        let registry = KeymapRegistry::load_from_dir(&dir);
        assert_eq!(registry.entries().len(), 17);

        let common = CommonKeymap::from_preset(KeymapPreset::Default);
        let (rendered, layout, _) =
            render_picker_with_keymap("custom-14", &registry, &default_labels(), &common)?;
        assert!(layout.modal.height <= 24);
        assert!(layout.modal.width <= 80);
        assert!(layout.offset > 0, "selection at end must scroll window");
        assert!(rendered.contains("custom · base: vim"));
        assert!(rendered.contains("(current)"));

        let last_row_y = layout.list.y + layout.list.height - 1;
        let hit = hit_list_row(
            layout.list,
            layout.offset,
            registry.entries().len(),
            Position::new(layout.list.x + 1, last_row_y),
        );
        assert_eq!(hit, Some(16));

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
