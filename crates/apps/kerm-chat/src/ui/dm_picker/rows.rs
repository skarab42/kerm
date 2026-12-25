//! User and Group Message row rendering for the `/msg` DM/GM picker modal.

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_tui::Theme;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, DmCandidate, DmPickerState, channel_kind_glyph},
    ui::{presence_dot, sidebar::truncate_to_width},
};

pub(super) fn user_row_line(
    state: &AppState,
    picker: &DmPickerState,
    candidate: DmCandidate<'_>,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let theme = &state.theme;
    let marker = if selected { "▸ " } else { "  " };
    let (base_style, muted_style) = row_styles(selected, theme);
    let (check_prefix, check_style) = check_badge(picker, candidate.user.id, selected, theme);
    let (dot, dot_color) = presence_dot(state.statuses.get(&candidate.user.id), theme);
    let self_suffix = state
        .is_me(candidate.user.id)
        .then(|| format!(" {}", t!("sidebar.self_dm_suffix")));
    let tag = candidate
        .existing_dm_id
        .is_none()
        .then(|| format!("  {}", t!("switcher.new_dm")));
    let suffix_w = self_suffix.as_deref().map_or(0, |s| Span::raw(s).width())
        + tag.as_deref().map_or(0, |s| Span::raw(s).width());
    let prefix_w =
        Span::raw(marker).width() + Span::raw(check_prefix).width() + Span::raw(dot).width() + 1;
    let body_budget = width.saturating_sub(prefix_w + suffix_w);

    let display = sanitize_terminal_text(candidate.user.display_label());
    let handle = sanitize_terminal_text(&candidate.user.username);
    let mut spans = vec![Span::styled(marker.to_owned(), base_style)];
    if !check_prefix.is_empty() {
        spans.push(Span::styled(check_prefix.to_owned(), check_style));
    }
    spans.push(Span::styled(dot.to_owned(), Style::default().fg(dot_color)));
    spans.push(Span::styled(" ".to_owned(), base_style));
    spans.extend(build_user_label_spans(
        &display,
        &handle,
        body_budget,
        base_style,
        muted_style,
    ));
    if let Some(suffix) = self_suffix {
        spans.push(Span::styled(suffix, muted_style));
    }
    if let Some(tag_text) = tag {
        spans.push(Span::styled(
            tag_text,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    Line::from(spans)
}

fn check_badge(
    picker: &DmPickerState,
    user_id: uuid::Uuid,
    selected: bool,
    theme: &Theme,
) -> (&'static str, Style) {
    let prefix = if picker.selected_peers.contains(&user_id) {
        "✓ "
    } else if picker.selected_peers.is_empty() {
        ""
    } else {
        "  "
    };
    let style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    };
    (prefix, style)
}

pub(super) fn group_row_line(
    channel: &Channel,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let glyph = format!("{} ", channel_kind_glyph(ChannelType::Group));
    let (base_style, muted_style) = row_styles(selected, theme);
    let glyph_style = if selected {
        base_style
    } else {
        Style::default().fg(theme.accent_secondary)
    };
    let tag = format!("  {}", t!("dm_picker.group_tag"));
    let prefix_w = Span::raw(marker).width() + Span::raw(&glyph).width();
    let tag_w = Span::raw(&tag).width();
    let body_budget = width.saturating_sub(prefix_w + tag_w);

    let raw_label = if channel.display_name.is_empty() {
        &channel.name
    } else {
        &channel.display_name
    };
    let label = truncate_to_width(&sanitize_terminal_text(raw_label), body_budget);
    Line::from(vec![
        Span::styled(marker.to_owned(), base_style),
        Span::styled(glyph, glyph_style),
        Span::styled(label, base_style),
        Span::styled(tag, muted_style),
    ])
}

fn row_styles(selected: bool, theme: &Theme) -> (Style, Style) {
    if selected {
        (
            theme.selection_style().add_modifier(Modifier::BOLD),
            theme.selection_style(),
        )
    } else {
        (
            Style::default().fg(theme.text),
            Style::default().fg(theme.text_muted),
        )
    }
}

fn build_user_label_spans(
    display: &str,
    handle: &str,
    budget: usize,
    base_style: Style,
    muted_style: Style,
) -> Vec<Span<'static>> {
    if display.eq_ignore_ascii_case(handle) {
        let text = truncate_to_width(&format!("@{handle}"), budget);
        return vec![Span::styled(text, base_style)];
    }
    let name = truncate_to_width(display, budget);
    let name_w = Span::raw(&name).width();
    let mut out = vec![Span::styled(name, base_style)];
    let rem = budget.saturating_sub(name_w);
    if rem >= 3 {
        let suffix = truncate_to_width(&format!(" @{handle}"), rem);
        out.push(Span::styled(suffix, muted_style));
    }
    out
}
