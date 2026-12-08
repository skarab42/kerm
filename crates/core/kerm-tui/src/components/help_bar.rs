//! Responsive Charm bottom help bar and bracketed modal footer builders.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::Theme;

/// Builds a responsive bare-key bottom help bar (no brackets, 2-space left margin).
///
/// Compacts spacing and drops lower-priority shortcuts on narrow terminals while keeping
/// the last entry (e.g. `/?` Help) pinned.
#[must_use]
pub fn build_responsive_help_bar(
    entries: &[(&str, String)],
    max_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let refs: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if bare_help_bar_width(&refs, 2) <= max_width {
        return build_bare_help_bar(&refs, "  ", theme);
    }
    if bare_help_bar_width(&refs, 1) <= max_width {
        return build_bare_help_bar(&refs, " ", theme);
    }
    let mut visible = refs;
    for drop_key in ["Tab", "Ctrl+C", "Ctrl+K"] {
        visible.retain(|(key, _)| *key != drop_key);
        if bare_help_bar_width(&visible, 2) <= max_width {
            return build_bare_help_bar(&visible, "  ", theme);
        }
        if bare_help_bar_width(&visible, 1) <= max_width {
            return build_bare_help_bar(&visible, " ", theme);
        }
    }
    while visible.len() > 2 && bare_help_bar_width(&visible, 1) > max_width {
        visible.remove(visible.len() - 2);
    }
    build_bare_help_bar(&visible, " ", theme)
}

/// Builds a bracketed keycap help bar line (`[key] action`) used in modals and onboarding/lobby.
#[must_use]
pub fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            format!("[{key}]"),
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

/// Computes the hit-test rectangle of the `"Esc"` binding rendered by [`build_help_bar_line`].
#[must_use]
pub fn modal_footer_esc_rect(area: Rect, bindings: &[(&str, &str)]) -> Option<Rect> {
    let mut x_offset: usize = 1; // leading space
    for (idx, &(key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            x_offset += 2;
        }
        let item_w = Span::raw(key).width() + 3 + Span::raw(action).width();
        if key == "Esc" {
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

fn bare_help_bar_width(bindings: &[(&str, &str)], gap: usize) -> usize {
    let mut total = 2;
    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            total += gap;
        }
        total += Span::raw(*key).width() + 1 + Span::raw(*action).width();
    }
    total
}

fn build_bare_help_bar(bindings: &[(&str, &str)], gap: &str, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw("  ")];
    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(gap.to_owned()));
        }
        spans.push(Span::styled(
            (*key).to_owned(),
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
