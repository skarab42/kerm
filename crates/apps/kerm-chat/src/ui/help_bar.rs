//! Responsive Charm-style key-hint help bar and modal footer builder.

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, FocusPane};

/// Renders the bottom Charm-style help bar, adapting spacing and optional items to `area.width`.
pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state);
    let max_width = usize::from(area.width);
    let line = build_responsive_help_bar(&entries, max_width, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn help_bar_entries(state: &AppState) -> Vec<(&'static str, String)> {
    let mut items = pane_help_entries(state);
    items.push(("Ctrl+K", t!("help.quick_switcher").into_owned()));
    items.push(("Tab", t!("help.focus").into_owned()));
    items.push(("Ctrl+C", t!("help.quit").into_owned()));
    // Always keep `/?` last and pinned as the discovery escape hatch on narrow terminals.
    items.push(("/?", t!("help.help_cmd").into_owned()));
    items
}

fn pane_help_entries(state: &AppState) -> Vec<(&'static str, String)> {
    let selected_post = selected_post_for_help(state);
    let pairs: Vec<(&'static str, &'static str)> = match state.focus {
        FocusPane::Composer => vec![("↵", "help.send"), ("Shift+↵", "help.newline")],
        FocusPane::Sidebar => vec![("↑/↓", "help.nav"), ("↵", "help.open")],
        FocusPane::Messages if selected_post.is_some() => {
            let mut items = vec![
                ("↵", "help.thread"),
                ("e", "help.edit"),
                ("d", "help.delete"),
                ("r", "help.react"),
            ];
            append_media_help_keys(&mut items, selected_post);
            items
        }
        FocusPane::Messages => vec![
            ("↑/↓", "help.scroll"),
            ("↵", "help.thread"),
            ("Alt+↑/↓", "help.switch"),
        ],
        FocusPane::ThreadMessages if selected_post.is_some() => {
            let mut items = vec![
                ("e", "help.edit"),
                ("d", "help.delete"),
                ("r", "help.react"),
            ];
            append_media_help_keys(&mut items, selected_post);
            items.push(("Esc", "help.close"));
            items
        }
        FocusPane::ThreadMessages => vec![
            ("↑/↓", "help.scroll"),
            ("↵", "help.reply"),
            ("Esc", "help.close"),
        ],
        FocusPane::ThreadComposer => vec![
            ("↵", "help.reply"),
            ("Shift+↵", "help.newline"),
            ("Esc", "help.close"),
        ],
    };
    pairs
        .into_iter()
        .map(|(key, i18n_key)| (key, t!(i18n_key).into_owned()))
        .collect()
}

fn selected_post_for_help(state: &AppState) -> Option<&kerm_chat_api::models::post::Post> {
    match state.focus {
        FocusPane::Messages => state
            .selected_post_id
            .and_then(|id| state.posts.iter().find(|p| p.id == id)),
        FocusPane::ThreadMessages => state.thread.as_deref().and_then(|t| {
            t.stream
                .selected_post_id
                .and_then(|id| t.stream.posts.iter().find(|p| p.id == id))
        }),
        _ => None,
    }
}

fn append_media_help_keys(
    items: &mut Vec<(&'static str, &'static str)>,
    post: Option<&kerm_chat_api::models::post::Post>,
) {
    let Some(post) = post else {
        return;
    };
    if crate::attachments::post_has_previewable(post) {
        items.push(("v", "help.preview"));
    }
    if crate::attachments::post_has_openable(post) {
        items.push(("o", "help.open"));
    }
    if crate::attachments::first_post_file(post).is_some() {
        items.push(("s", "help.save"));
    }
}

fn build_responsive_help_bar(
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
    // Drop global shortcuts first while keeping contextual actions and `/?` Help pinned.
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
    // If still too tight, drop from the item right before pinned `/?`.
    while visible.len() > 2 && bare_help_bar_width(&visible, 1) > max_width {
        visible.remove(visible.len() - 2);
    }
    build_bare_help_bar(&visible, " ", theme)
}

fn bare_help_bar_width(bindings: &[(&str, &str)], gap: usize) -> usize {
    let mut total = 2; // 2-space left margin matching status strip
    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            total += gap;
        }
        total += Span::raw(*key).width() + 1 + Span::raw(*action).width(); // `key action`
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

/// Builds a consistent Charm-style help bar line with bracketed high-contrast keycap badges.
pub(crate) fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    build_help_bar_with_gap(bindings, "  ", theme)
}

/// Renders a modal footer help bar and records the `"Esc"` cue's hit-rect in `modal_cancel_btn`.
pub(crate) fn render_modal_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[(&str, &str)],
    state: &AppState,
) {
    let mut x_offset: usize = 1; // leading space
    for (idx, &(key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            x_offset += 2;
        }
        let item_w = Span::raw(key).width() + 3 + Span::raw(action).width();
        if key == "Esc" {
            let mut regions = state.layout.get();
            let x = area
                .x
                .saturating_add(u16::try_from(x_offset).unwrap_or(u16::MAX));
            let w = u16::try_from(item_w)
                .unwrap_or(u16::MAX)
                .min(area.right().saturating_sub(x));
            regions.modal_cancel_btn = Rect::new(x, area.y, w, 1);
            state.layout.set(regions);
        }
        x_offset += item_w;
    }
    let line = build_help_bar_line(bindings, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn build_help_bar_with_gap(bindings: &[(&str, &str)], gap: &str, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];

    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(gap.to_owned()));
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
