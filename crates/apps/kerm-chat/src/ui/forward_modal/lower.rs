//! Lower sections of the Forward Post modal: optional comment composer, compact preview card,
//! feedback row, and dynamic keymap footer.

use kerm_chat_core::{forward::check_forwarded_message_length, messages::AuthorKind};
use kerm_tui::{
    Theme, modal_filterable_cancel_key, modal_filterable_confirm_key, render_modal_divider,
    truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    format::{format_hhmm, sanitize_multiline_text, sanitize_terminal_text},
    state::{AppState, ForwardModalFocus, ForwardPostModalState},
    ui::{
        composer::format_length_badge,
        help_bar::{
            ModalNavMode, push_footer_key, render_nav_tab_confirm_cancel_footer,
            render_owned_modal_footer,
        },
        message_item::build_bot_badge,
    },
};

/// Renders the shared lower half of the Forward Post modal (comment, preview, feedback, footer).
pub(super) fn render_lower_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
    is_private: bool,
) {
    let comment_h = if area.height >= 10 { 2 } else { 1 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),         // 0: divider
            Constraint::Length(1),         // 1: comment label + length badge
            Constraint::Length(comment_h), // 2: comment textarea
            Constraint::Length(1),         // 3: divider
            Constraint::Min(3),            // 4: preview card
            Constraint::Length(1),         // 5: feedback
            Constraint::Length(1),         // 6: footer
        ])
        .split(area);

    render_modal_divider(frame, chunks[0], &state.theme);
    render_comment_section(frame, chunks[1], chunks[2], state, modal);
    render_modal_divider(frame, chunks[3], &state.theme);
    render_preview_card(frame, chunks[4], modal, &state.theme);
    render_feedback_row(frame, chunks[5], state, modal);
    render_footer(frame, chunks[6], state, is_private);
}

fn render_comment_section(
    frame: &mut Frame<'_>,
    label_area: Rect,
    input_area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
) {
    let theme = &state.theme;
    let focused = modal.focus == ForwardModalFocus::Comment;
    let label_text = t!("forward.comment_label").into_owned();
    let label_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let status = check_forwarded_message_length(
        &modal.comment_text(),
        &modal.permalink,
        state.max_post_size,
    );
    let badge = format_length_badge(status, label_area.width, theme);

    let header_line = if let Some((badge_text, badge_style)) = badge {
        let label_w = Span::raw(&label_text).width();
        let badge_w = Span::raw(&badge_text).width();
        let gap = usize::from(label_area.width).saturating_sub(label_w + badge_w);
        Line::from(vec![
            Span::styled(label_text, label_style),
            Span::raw(" ".repeat(gap.max(1))),
            Span::styled(badge_text, badge_style),
        ])
    } else {
        Line::from(Span::styled(label_text, label_style))
    };
    frame.render_widget(Paragraph::new(header_line), label_area);

    kerm_tui::fill_surface(frame, input_area, theme.surface_input);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(input_area);
    let (bar_glyph, bar_style) = kerm_tui::input_accent_bar(focused, theme);
    let bar_lines: Vec<Line<'static>> = (0..cols[0].height)
        .map(|_| Line::from(Span::styled(format!("{bar_glyph} "), bar_style)))
        .collect();
    frame.render_widget(Paragraph::new(bar_lines), cols[0]);
    frame.render_widget(&modal.comment, cols[1]);
}

fn render_preview_card(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &ForwardPostModalState,
    theme: &Theme,
) {
    if area.height == 0 || area.width < 4 {
        return;
    }
    let bar_color = if theme.monochrome {
        Color::Reset
    } else {
        theme.accent_secondary
    };
    let bar = Span::styled("┃ ", Style::default().fg(bar_color));
    let card_w = usize::from(area.width).saturating_sub(2);
    let mut lines = Vec::with_capacity(usize::from(area.height));

    lines.push(build_preview_header(modal, bar.clone(), card_w, theme));

    let body_rows = usize::from(area.height).saturating_sub(2).clamp(1, 2);
    let clean_body = sanitize_multiline_text(&modal.preview_summary);
    for part in split_preview_lines(&clean_body, card_w, body_rows) {
        lines.push(Line::from(vec![
            bar.clone(),
            Span::styled(part, Style::default().fg(theme.text)),
        ]));
    }

    let source = truncate_to_width(&modal.source_channel_label, card_w);
    lines.push(Line::from(vec![
        bar,
        Span::styled(source, Style::default().fg(theme.text_muted)),
    ]));

    frame.render_widget(Paragraph::new(lines), area);
}

fn build_preview_header(
    modal: &ForwardPostModalState,
    bar: Span<'static>,
    card_w: usize,
    theme: &Theme,
) -> Line<'static> {
    let time_str = format!("  {}", format_hhmm(modal.timestamp));
    let mut header = vec![bar];
    let nick_style = Style::default()
        .fg(theme.nick_color(&modal.author_name))
        .add_modifier(Modifier::BOLD);
    if modal.author_kind == AuthorKind::Bot {
        let bot_badge = build_bot_badge(theme);
        let budget = card_w.saturating_sub(bot_badge.width() + 1 + Span::raw(&time_str).width());
        header.push(Span::styled(
            truncate_to_width(&modal.author_name, budget.max(1)),
            nick_style,
        ));
        header.push(Span::raw(" "));
        header.push(bot_badge);
    } else {
        let budget = card_w.saturating_sub(Span::raw(&time_str).width());
        header.push(Span::styled(
            truncate_to_width(&modal.author_name, budget.max(1)),
            nick_style,
        ));
    }
    header.push(Span::styled(
        time_str,
        Style::default().fg(theme.text_muted),
    ));
    Line::from(header)
}

fn split_preview_lines(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    let raw_lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if raw_lines.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::with_capacity(max_lines);
    for (idx, line) in raw_lines.iter().take(max_lines).enumerate() {
        let is_last_slot = idx + 1 == max_lines && raw_lines.len() > max_lines;
        let truncated = if is_last_slot {
            truncate_to_width(&format!("{line}…"), width)
        } else {
            truncate_to_width(line, width)
        };
        out.push(truncated);
    }
    out
}

fn render_feedback_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ForwardPostModalState,
) {
    let theme = &state.theme;
    let line = if modal.submitting {
        let spinner = state.spinner_glyph();
        Line::from(Span::styled(
            format!("{spinner} {}", t!("forward.submitting")),
            Style::default().fg(theme.text_muted),
        ))
    } else if let Some(err) = &modal.error {
        let clean = truncate_to_width(&sanitize_terminal_text(err), usize::from(area.width));
        Line::from(Span::styled(
            clean,
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        return;
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, is_private: bool) {
    let send_label = t!("forward.footer_send");
    let cancel_label = t!("switcher.cancel");
    if is_private {
        let mut items = Vec::with_capacity(2);
        push_footer_key(
            &mut items,
            modal_filterable_confirm_key(&state.keymap.common),
            send_label,
        );
        push_footer_key(
            &mut items,
            modal_filterable_cancel_key(&state.keymap.common),
            cancel_label,
        );
        render_owned_modal_footer(frame, area, &items, state);
    } else {
        let nav_label = t!("help.nav");
        let tab_label = t!("forward.footer_comment");
        render_nav_tab_confirm_cancel_footer(
            frame,
            area,
            state,
            ModalNavMode::Filterable,
            (&nav_label, &tab_label, &send_label, &cancel_label),
        );
    }
}
