//! Dedicated Drafts & Scheduled view (`Drafts` / `Scheduled` tabs) list pane.

mod rows;

use kerm_tui::pair_key;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};
use rust_i18n::t;

use self::rows::{build_draft_row, build_scheduled_row};
use super::threads_view::{
    clamped_two_row_list_rect, compute_tab_rects, render_tabbed_view_shell, tab_style,
};
use crate::{
    keymap::ChatDraftsAction,
    state::{AppState, DraftsTab, FocusPane, Overlay},
};

/// Renders the dedicated Drafts & Scheduled workspace panel.
pub(crate) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::DraftsList && state.overlay == Overlay::None;
    render_tabbed_view_shell(frame, area, state, focused, (render_header, render_body));
}

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState, focused: bool) {
    let theme = &state.theme;
    let title = format!(" ✎ {}  ", t!("drafts_view.title"));
    let drafts_label = format_tab_label("drafts_view.tab_drafts", state.drafts.len());
    let scheduled_label = format_tab_label("drafts_view.tab_scheduled", state.scheduled.len());
    let sep = " · ";

    let title_w = u16::try_from(Span::raw(&title).width()).unwrap_or(0);
    let drafts_w = u16::try_from(Span::raw(&drafts_label).width()).unwrap_or(0);
    let sep_w = u16::try_from(Span::raw(sep).width()).unwrap_or(0);
    let scheduled_w = u16::try_from(Span::raw(&scheduled_label).width()).unwrap_or(0);
    let (drafts_rect, scheduled_rect) =
        compute_tab_rects(area, (title_w, drafts_w, sep_w, scheduled_w));
    let mut regions = state.layout.get();
    regions.drafts_tab_drafts = drafts_rect;
    regions.drafts_tab_scheduled = scheduled_rect;
    state.layout.set(regions);

    let hint = pair_key(
        state.keymap.drafts.primary_key(ChatDraftsAction::MoveLeft),
        state.keymap.drafts.primary_key(ChatDraftsAction::MoveRight),
    )
    .map(|key| format!("{} ", t!("drafts_view.switch_tab_hint", key = key.as_str())));
    let left_w = usize::from(title_w + drafts_w + sep_w + scheduled_w);
    let right_w = hint.as_deref().map_or(0, |h| Span::raw(h).width());
    let pad = usize::from(area.width)
        .saturating_sub(left_w + right_w + 1)
        .max(1);

    let title_color = if focused { theme.accent } else { theme.text };
    let mut spans = vec![
        Span::styled(
            title,
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            drafts_label,
            tab_style(state.drafts_view.tab == DraftsTab::Drafts, theme),
        ),
        Span::styled(sep, Style::default().fg(theme.text_muted)),
        Span::styled(
            scheduled_label,
            tab_style(state.drafts_view.tab == DraftsTab::Scheduled, theme),
        ),
    ];
    if let Some(hint) = hint
        && left_w + right_w + 2 <= usize::from(area.width)
    {
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(hint, Style::default().fg(theme.text_muted)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn format_tab_label(key: &str, count: usize) -> String {
    let base = t!(key);
    if count > 0 {
        format!("{base} ({count})")
    } else {
        base.into_owned()
    }
}

fn map_indexed_items<T>(
    items: &[T],
    selected_idx: usize,
    build: impl Fn(&T, bool) -> ListItem<'static>,
) -> Vec<ListItem<'static>> {
    items
        .iter()
        .enumerate()
        .map(|(idx, item)| build(item, idx == selected_idx))
        .collect()
}

fn build_drafts_view_items(
    state: &AppState,
    width: usize,
    focused: bool,
) -> Vec<ListItem<'static>> {
    let sel = state.drafts_view.selected_index;
    match state.drafts_view.tab {
        DraftsTab::Drafts => {
            let entries = state.sorted_draft_entries();
            map_indexed_items(&entries, sel, |d, s| {
                build_draft_row(d, s, focused, width, state)
            })
        }
        DraftsTab::Scheduled => {
            let entries = state.sorted_scheduled_entries();
            map_indexed_items(&entries, sel, |e, s| {
                build_scheduled_row(e, s, focused, width, state)
            })
        }
    }
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &AppState, focused: bool) {
    let items = build_drafts_view_items(state, usize::from(area.width), focused);
    if items.is_empty() {
        render_empty_state(frame, area, state);
        let mut regions = state.layout.get();
        regions.drafts_list = area;
        regions.drafts_list_offset = 0;
        state.layout.set(regions);
        return;
    }

    let visible_rows = usize::from(area.height / 2).max(1);
    let selected = state
        .drafts_view
        .selected_index
        .min(items.len().saturating_sub(1));
    let mut offset = state.drafts_view.scroll_offset.get();
    if selected < offset {
        offset = selected;
    } else if selected >= offset + visible_rows {
        offset = selected + 1 - visible_rows;
    }
    state.drafts_view.scroll_offset.set(offset);

    let total_items = items.len();
    let mut list_state = ListState::default()
        .with_selected(Some(selected))
        .with_offset(offset);
    frame.render_stateful_widget(List::new(items), area, &mut list_state);

    let rendered_offset = list_state.offset();
    state.drafts_view.scroll_offset.set(rendered_offset);
    let mut regions = state.layout.get();
    regions.drafts_list = clamped_two_row_list_rect(area, total_items, rendered_offset);
    regions.drafts_list_offset = rendered_offset;
    state.layout.set(regions);
}

fn render_empty_state(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let msg = match state.drafts_view.tab {
        DraftsTab::Drafts => t!("drafts_view.empty_drafts").into_owned(),
        DraftsTab::Scheduled => state
            .keymap
            .composer
            .primary_key(crate::keymap::ChatComposerAction::ScheduleMessage)
            .map_or_else(
                || t!("drafts_view.empty_scheduled_no_key").into_owned(),
                |key| t!("drafts_view.empty_scheduled", key = key.as_str()).into_owned(),
            ),
    };
    let prompt_h = area.height.min(2);
    let mid_y = area.y + area.height.saturating_sub(prompt_h) / 2;
    let prompt_area = Rect {
        x: area.x,
        y: mid_y,
        width: area.width,
        height: prompt_h,
    };
    let line = Line::from(Span::styled(
        msg,
        Style::default()
            .fg(state.theme.text_muted)
            .add_modifier(Modifier::DIM),
    ));
    frame.render_widget(
        Paragraph::new(line)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        prompt_area,
    );
}
