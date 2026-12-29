//! Responsive bottom help bar and frameless modal/lobby footer builders.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{CommonGlobalAction, CommonKeymap, CommonModalAction, CommonNavAction, Keymap, Theme};

const BARE_LEAD: &str = "  ";
const BARE_GAP_WIDE: &str = "  ";
const BARE_GAP_COMPACT: &str = " ";
const FOOTER_LEAD: &str = " ";
const FOOTER_GAP: &str = "  ";

/// Builds a responsive bare-key bottom help bar (no brackets, 2-space left margin).
///
/// Compacts spacing and drops lower-priority shortcuts on narrow terminals in `drop_priority`
/// order while keeping the last entry (e.g. `/?` Help) pinned.
#[must_use]
pub fn build_responsive_help_bar(
    bindings: &[(&str, &str)],
    max_width: u16,
    drop_priority: &[&str],
    theme: &Theme,
) -> Line<'static> {
    let max_width = usize::from(max_width);
    if let Some(line) = try_bare_help_bar(bindings, max_width, theme) {
        return line;
    }
    let mut visible = bindings.to_vec();
    for &drop_key in drop_priority {
        drop_unpinned_key(&mut visible, drop_key);
        if let Some(line) = try_bare_help_bar(&visible, max_width, theme) {
            return line;
        }
    }
    loop {
        let line = build_bare_help_bar(&visible, BARE_GAP_COMPACT, theme);
        if visible.len() <= 1 || line.width() <= max_width {
            return line;
        }
        visible.remove(visible.len() - 2);
    }
}

fn drop_unpinned_key(visible: &mut Vec<(&str, &str)>, drop_key: &str) {
    let last_idx = visible.len().saturating_sub(1);
    let mut idx = 0;
    visible.retain(|(key, _)| {
        let keep = idx == last_idx || *key != drop_key;
        idx += 1;
        keep
    });
}

/// Builds a bare-keycap help bar line (`key action`) used in modals and onboarding/lobby.
#[must_use]
pub fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(FOOTER_LEAD)];
    for (idx, &(key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(FOOTER_GAP));
        }
        let (key_text, action_text) = footer_item_parts(key, action);
        spans.push(Span::styled(
            key_text,
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            action_text,
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

/// Computes the hit-test rectangle of the `"Esc"` binding rendered by [`build_help_bar_line`].
#[must_use]
pub fn modal_footer_esc_rect(area: Rect, bindings: &[(&str, &str)]) -> Option<Rect> {
    modal_footer_key_rect(area, bindings, "Esc")
}

/// Computes the hit-test rectangle of the binding matching `target_key` rendered by
/// [`build_help_bar_line`].
#[must_use]
pub fn modal_footer_key_rect(
    area: Rect,
    bindings: &[(&str, &str)],
    target_key: &str,
) -> Option<Rect> {
    let mut x_offset = Span::raw(FOOTER_LEAD).width();
    let gap_w = Span::raw(FOOTER_GAP).width();
    for (idx, &(key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            x_offset += gap_w;
        }
        let item_w = footer_item_width(key, action);
        if key == target_key {
            let x = area
                .x
                .saturating_add(u16::try_from(x_offset).unwrap_or(u16::MAX));
            let w = u16::try_from(item_w)
                .unwrap_or(u16::MAX)
                .min(area.right().saturating_sub(x));
            return Some(Rect::new(x, area.y, w, 1));
        }
        x_offset += item_w;
    }
    None
}

/// Formats a complementary key pair compactly (e.g. `Alt+↑` + `Alt+↓` -> `Alt+↑/↓`, `k` + `j` -> `k/j`).
#[must_use]
pub fn pair_key(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(a), Some(b)) => {
            if let (Some((pa, ka)), Some((pb, kb))) = (a.rsplit_once('+'), b.rsplit_once('+'))
                && pa == pb
            {
                return Some(format!("{pa}+{ka}/{kb}"));
            }
            Some(format!("{a}/{b}"))
        }
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

/// Resolves the primary modal cancel/dismiss key (`Dismiss`, falling back to `Cancel`).
#[must_use]
pub fn modal_cancel_key(common: &CommonKeymap) -> Option<String> {
    common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .or_else(|| common.nav.primary_key(CommonNavAction::Cancel))
}

/// Resolves the primary modal confirm key (`Confirm`).
#[must_use]
pub fn modal_confirm_key(common: &CommonKeymap) -> Option<String> {
    common.nav.primary_key(CommonNavAction::Confirm)
}

/// Renders a modal footer bar and returns the hit-test rectangle of `cancel_key`.
pub(crate) fn render_modal_footer_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    owned_bindings: &[(String, &str)],
    cancel_key: Option<&str>,
    theme: &Theme,
) -> Option<Rect> {
    let bindings: Vec<(&str, &str)> = owned_bindings
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .collect();
    let cancel_btn = cancel_key.and_then(|key| modal_footer_key_rect(area, &bindings, key));
    frame.render_widget(Paragraph::new(build_help_bar_line(&bindings, theme)), area);
    cancel_btn
}

fn keymap_pair<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    map: &Keymap<A>,
    (first, second): (A, A),
    non_printable: bool,
) -> Option<String> {
    let pick = |a| {
        if non_printable {
            map.primary_non_printable_key(a)
        } else {
            map.primary_key(a)
        }
    };
    pair_key(pick(first), pick(second))
}

/// Resolves the primary vertical navigation key pair (`MoveUp`/`MoveDown`).
#[must_use]
pub fn modal_nav_ud_key(common: &CommonKeymap) -> Option<String> {
    use CommonNavAction::{MoveDown, MoveUp};
    keymap_pair(&common.nav, (MoveUp, MoveDown), false)
}

/// Resolves the primary horizontal navigation key pair (`MoveLeft`/`MoveRight`).
#[must_use]
pub fn modal_nav_lr_key(common: &CommonKeymap) -> Option<String> {
    use CommonNavAction::{MoveLeft, MoveRight};
    keymap_pair(&common.nav, (MoveLeft, MoveRight), false)
}

/// Resolves the primary modal filter cycle key pair (`FilterPrev`/`FilterNext`, e.g. `Alt+←/→`).
#[must_use]
pub fn modal_filter_lr_key(common: &CommonKeymap) -> Option<String> {
    use CommonModalAction::{FilterNext, FilterPrev};
    keymap_pair(&common.modal, (FilterPrev, FilterNext), false)
}

/// Resolves the primary non-printable modal filter cycle key pair (`FilterPrev`/`FilterNext`) for
/// filterable text-input modals where bare printable keys type into the query box.
#[must_use]
pub fn modal_filterable_filter_lr_key(common: &CommonKeymap) -> Option<String> {
    use CommonModalAction::{FilterNext, FilterPrev};
    keymap_pair(&common.modal, (FilterPrev, FilterNext), true)
}

/// Resolves the primary focus-cycle key (`FocusNext`).
#[must_use]
pub fn modal_focus_next_key(common: &CommonKeymap) -> Option<String> {
    common.global.primary_key(CommonGlobalAction::FocusNext)
}

/// Resolves the primary vertical navigation key pair (`MoveUp`/`MoveDown`) for filterable
/// text-input modals, skipping bare printable bindings (such as Vim `k`/`j`) that route to the
/// filter query box.
#[must_use]
pub fn modal_filterable_nav_ud_key(common: &CommonKeymap) -> Option<String> {
    use CommonNavAction::{MoveDown, MoveUp};
    keymap_pair(&common.nav, (MoveUp, MoveDown), true)
}

/// Resolves the primary confirm key (`Confirm`) for filterable text-input modals, skipping bare
/// printable bindings that route to the filter query box.
#[must_use]
pub fn modal_filterable_confirm_key(common: &CommonKeymap) -> Option<String> {
    common
        .nav
        .primary_non_printable_key(CommonNavAction::Confirm)
}

/// Resolves the primary cancel/dismiss key for filterable text-input modals (`Dismiss`, which runs
/// globally before text input, falling back to a non-printable `Cancel` binding).
#[must_use]
pub fn modal_filterable_cancel_key(common: &CommonKeymap) -> Option<String> {
    common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .or_else(|| {
            common
                .nav
                .primary_non_printable_key(CommonNavAction::Cancel)
        })
}

/// Resolves the compact navigation cue (`FocusNext` + `MoveUp`/`MoveDown`, e.g. `Tab/↑↓` or
/// `Tab/k/j`) for simple list pickers.
#[must_use]
pub fn modal_picker_nav_key(common: &CommonKeymap) -> Option<String> {
    let up = common.nav.primary_key(CommonNavAction::MoveUp);
    let down = common.nav.primary_key(CommonNavAction::MoveDown);
    let move_cue = match (up, down) {
        (Some(u), Some(d)) if u == "↑" && d == "↓" => Some("↑↓".to_owned()),
        (Some(u), Some(d)) => Some(format!("{u}/{d}")),
        (Some(u), None) => Some(u),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    };
    pair_key(modal_focus_next_key(common), move_cue)
}

fn footer_item_parts(key: &str, action: &str) -> (String, String) {
    (key.to_owned(), format!(" {action}"))
}

fn footer_item_width(key: &str, action: &str) -> usize {
    let (key_text, action_text) = footer_item_parts(key, action);
    Span::raw(key_text).width() + Span::raw(action_text).width()
}

fn try_bare_help_bar(
    bindings: &[(&str, &str)],
    max_width: usize,
    theme: &Theme,
) -> Option<Line<'static>> {
    for gap in [BARE_GAP_WIDE, BARE_GAP_COMPACT] {
        let line = build_bare_help_bar(bindings, gap, theme);
        if line.width() <= max_width {
            return Some(line);
        }
    }
    None
}

fn build_bare_help_bar(bindings: &[(&str, &str)], gap: &str, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(BARE_LEAD)];
    for (idx, &(key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(gap.to_owned()));
        }
        spans.push(Span::styled(
            key.to_owned(),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!(" {action}"),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, buffer::Cell, layout::Rect, widgets::Paragraph};

    use super::{build_help_bar_line, build_responsive_help_bar, modal_footer_esc_rect};
    use crate::Theme;

    fn render_esc_slice(
        area: Rect,
        bindings: &[(&str, &str)],
    ) -> Result<(Rect, String), Box<dyn std::error::Error>> {
        let mut terminal = Terminal::new(TestBackend::new(80, 5))?;
        let theme = Theme::monochrome();
        let line = build_help_bar_line(bindings, &theme);

        terminal.draw(|frame| {
            frame.render_widget(Paragraph::new(line), area);
        })?;

        let rect = modal_footer_esc_rect(area, bindings).ok_or("expected Esc binding rect")?;
        let buf = terminal.backend().buffer();
        let slice: String = (rect.x..rect.right())
            .filter_map(|x| buf.cell((x, rect.y)).map(Cell::symbol))
            .collect();
        Ok((rect, slice))
    }

    #[test]
    fn modal_footer_esc_rect_matches_rendered_buffer_slice()
    -> Result<(), Box<dyn std::error::Error>> {
        let area = Rect::new(3, 2, 60, 1);
        let bindings = &[("Enter", "Select"), ("Esc", "Close")];
        let (rect, slice) = render_esc_slice(area, bindings)?;

        assert_eq!(rect.y, area.y);
        assert_eq!(rect.height, 1);
        assert_eq!(slice, "Esc Close");
        Ok(())
    }

    #[test]
    fn modal_footer_esc_rect_handles_unicode_preceding_bindings()
    -> Result<(), Box<dyn std::error::Error>> {
        let area = Rect::new(0, 0, 70, 1);
        let bindings = &[
            ("↑/↓", "Déplacer"),
            ("Enter", "Sélectionner"),
            ("Esc", "Fermer"),
        ];
        let (_rect, slice) = render_esc_slice(area, bindings)?;

        assert_eq!(slice, "Esc Fermer");
        Ok(())
    }

    #[test]
    fn modal_footer_esc_rect_returns_none_without_esc_binding() {
        let area = Rect::new(0, 0, 40, 1);
        let bindings = &[("Enter", "Select"), ("Tab", "Next")];
        assert_eq!(modal_footer_esc_rect(area, bindings), None);
    }

    #[test]
    fn responsive_help_bar_respects_caller_drop_priority_and_pins_tail() {
        let theme = Theme::monochrome();
        let bindings = &[
            ("m", "Mic"),
            ("v", "Cam"),
            ("h", "Hand"),
            ("w", "Video"),
            ("a", "Audio"),
            ("Tab", "Chat"),
            ("l", "Leave"),
            ("?", "Help"),
            ("Ctrl+C", "Quit"),
        ];

        let line = build_responsive_help_bar(bindings, 60, &["a", "w", "h", "Tab"], &theme);
        let text = line.to_string();
        assert!(line.width() <= 60);
        assert!(!text.contains("a Audio"));
        assert!(!text.contains("w Video"));
        assert!(text.contains("h Hand"));
        assert!(text.contains("Tab Chat"));
        assert!(text.ends_with("Ctrl+C Quit"));

        let alt = build_responsive_help_bar(bindings, 60, &["Tab", "l", "a"], &theme);
        let alt_text = alt.to_string();
        assert!(alt.width() <= 60);
        assert!(!alt_text.contains("Tab Chat"));
        assert!(!alt_text.contains("l Leave"));
        assert!(alt_text.contains("a Audio"));
        assert!(alt_text.contains("w Video"));
        assert!(alt_text.ends_with("Ctrl+C Quit"));

        // Even if the tail key appears in drop_priority or width is very narrow, tail stays pinned.
        let narrow = build_responsive_help_bar(bindings, 16, &["Ctrl+C", "a", "w"], &theme);
        assert_eq!(narrow.to_string(), "  Ctrl+C Quit");
    }

    #[test]
    fn modal_key_helpers_resolve_defaults_overrides_and_unbinding() {
        let default = crate::CommonKeymap::from_preset(crate::KeymapPreset::Default);
        assert_eq!(super::modal_cancel_key(&default).as_deref(), Some("Esc"));
        assert_eq!(super::modal_confirm_key(&default).as_deref(), Some("↵"));
        assert_eq!(super::modal_nav_ud_key(&default).as_deref(), Some("↑/↓"));
        assert_eq!(super::modal_nav_lr_key(&default).as_deref(), Some("←/→"));
        assert_eq!(
            super::modal_focus_next_key(&default).as_deref(),
            Some("Tab")
        );

        let vim = crate::CommonKeymap::from_preset(crate::KeymapPreset::Vim);
        assert_eq!(super::modal_nav_ud_key(&vim).as_deref(), Some("k/j"));
        assert_eq!(super::modal_nav_lr_key(&vim).as_deref(), Some("h/l"));
        assert_eq!(
            super::modal_filterable_nav_ud_key(&vim).as_deref(),
            Some("↑/↓")
        );
        assert_eq!(
            super::modal_filterable_confirm_key(&vim).as_deref(),
            Some("↵")
        );

        assert_eq!(
            super::pair_key(Some("Alt+↑".to_owned()), Some("Alt+↓".to_owned())).as_deref(),
            Some("Alt+↑/↓")
        );
        assert_eq!(
            super::pair_key(Some("k".to_owned()), None).as_deref(),
            Some("k")
        );
        assert_eq!(super::pair_key(None, None), None);

        let fallback = crate::CommonKeymap::load(
            crate::KeymapPreset::Default,
            &crate::KeymapFile::parse_toml(
                "[common.global]\ndismiss = []\nfocus_next = []\n\
                 [common.nav]\ncancel = [\"q\", \"Ctrl+G\"]\nconfirm = [\"y\"]\n",
            ),
        );
        assert_eq!(super::modal_cancel_key(&fallback).as_deref(), Some("q"));
        assert_eq!(
            super::modal_filterable_cancel_key(&fallback).as_deref(),
            Some("Ctrl+G")
        );
        assert_eq!(super::modal_filterable_confirm_key(&fallback), None);
        assert_eq!(super::modal_focus_next_key(&fallback), None);
    }
}
