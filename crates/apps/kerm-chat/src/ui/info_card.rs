//! Centered Markdown RHS info card modal (`C` on a selected message with `props.card`).

use kerm_tui::{modal_cancel_key, modal_nav_lr_key, modal_nav_ud_key, pair_key};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    help_bar::push_footer_key,
    render_modal_footer,
    scrollable_text::{
        ScrollableTextSpec, fit_footer_pairs, render_document_modal_frame, render_scrollable_text,
    },
    sidebar::truncate_to_width,
};
use crate::{
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    keymap::ChatMessagesAction,
    state::{AppState, InfoCardModalState, render_cache::PreviewCacheKey},
};

/// Renders the centered post info card (`props.card`) Markdown modal.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    card: &InfoCardModalState,
) {
    let max_w = area.width.saturating_sub(4).clamp(40, 96);
    let raw_title = format!(
        "ℹ {} — {}",
        t!("messages.info_card_title"),
        sanitize_terminal_text(&card.author)
    );
    let title_w = usize::from(area.width.min(max_w)).saturating_sub(4);
    let title = truncate_to_width(&raw_title, title_w);
    let inner = render_document_modal_frame(frame, area, &title, state);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // post timestamp subtitle
            Constraint::Min(4),    // scrollable Markdown body
            Constraint::Length(1), // dynamic keycap footer
        ])
        .split(inner);

    let timestamp = format_scheduled_timestamp(card.create_at);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&timestamp, usize::from(chunks[0].width)),
            Style::default().fg(state.theme.text_muted),
        ))),
        chunks[0],
    );

    render_scrollable_text(
        frame,
        chunks[1],
        state,
        &ScrollableTextSpec {
            cache: &card.text_cache,
            cache_key: PreviewCacheKey {
                request_id: card.request_id,
                width: usize::from(chunks[1].width),
                theme: state.theme,
                is_markdown: true,
                code_line_numbers: state.code_line_numbers,
            },
            raw: &card.raw_markdown,
            filename: "card.md",
            scroll: card.scroll,
            scroll_x: card.scroll_x,
            chat_markdown: true,
        },
    );

    render_footer(frame, chunks[2], state);
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let km = &state.keymap;
    let scroll = modal_nav_ud_key(&km.common);
    let has_hscroll = state.layout.get().overlay_max_scroll_x > 0;
    let pan = has_hscroll
        .then(|| {
            let hscroll = pair_key(
                km.messages.primary_key(ChatMessagesAction::ScrollLeft),
                km.messages.primary_key(ChatMessagesAction::ScrollRight),
            );
            modal_nav_lr_key(&km.common).or(hscroll)
        })
        .flatten();
    let copy = km.messages.primary_key(ChatMessagesAction::Copy);
    let close = modal_cancel_key(&km.common);

    let mut owned = Vec::with_capacity(4);
    push_footer_key(&mut owned, scroll.clone(), t!("help.scroll"));
    push_footer_key(&mut owned, pan.clone(), t!("help.pan"));
    push_footer_key(&mut owned, copy, t!("help.copy"));
    push_footer_key(&mut owned, close, t!("help_modal.close"));

    let mut pairs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(key, label)| (key.as_str(), label.as_str()))
        .collect();
    let drop_order: Vec<&str> = [pan.as_deref(), scroll.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    fit_footer_pairs(
        &mut pairs,
        usize::from(area.width),
        &drop_order,
        &state.theme,
    );
    render_modal_footer(frame, area, &pairs, state);
}
