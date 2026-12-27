//! Centered confirmation modal for deleting an own post (`d`).

use kerm_tui::{
    ModalFrameSpec, modal_cancel_key, modal_confirm_key, modal_filterable_cancel_key,
    modal_filterable_confirm_key, render_modal_frame_with_padding,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::state::{AppState, DeleteConfirmState};

/// Renders a centered confirmation modal frame, records its outer rect, and returns its inner area.
pub(super) fn render_confirm_modal_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: ModalFrameSpec<'_>,
) -> Rect {
    let modal = render_modal_frame_with_padding(frame, area, spec, &state.theme);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);
    modal.inner
}

/// Renders a centered accent-bordered input modal frame clamped to `area` with standard padding.
pub(super) fn render_accent_modal_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (max_w, max_h): (u16, u16),
    title: &str,
) -> Rect {
    let size = (
        max_w.min(area.width.saturating_sub(2)),
        max_h.min(area.height.saturating_sub(2)),
    );
    render_confirm_modal_frame(
        frame,
        area,
        state,
        ModalFrameSpec {
            size,
            padding: Padding::new(2, 2, 1, 0),
            title,
            border_style: Some(Style::default().fg(state.theme.accent)),
        },
    )
}

/// Renders a modal's inline feedback row (spinner when submitting, sanitized error, or muted hint).
pub(super) fn render_modal_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (submitting, submitting_label): (bool, &str),
    (error, hint): (Option<&str>, Option<&str>),
) {
    let theme = &state.theme;
    let line = if submitting {
        let spinner = state.spinner_glyph();
        Line::from(Span::styled(
            format!(" {spinner} {submitting_label}"),
            Style::default().fg(theme.accent_secondary),
        ))
    } else if let Some(err) = error {
        let safe = crate::format::sanitize_terminal_text(err);
        Line::from(Span::styled(
            format!(" {safe}"),
            Style::default().fg(theme.error),
        ))
    } else if let Some(hint_text) = hint {
        Line::from(Span::styled(
            format!(" {hint_text}"),
            Style::default().fg(theme.text_muted),
        ))
    } else {
        Line::default()
    };
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
}

/// Renders the delete-post confirmation modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &DeleteConfirmState,
) {
    let title = t!("delete_confirm.title");
    let inner = render_confirm_modal_frame(
        frame,
        area,
        state,
        ModalFrameSpec {
            size: (56, 9),
            padding: Padding::new(2, 2, 1, 0),
            title: &title,
            border_style: Some(Style::default().fg(state.theme.error)),
        },
    );
    render_modal_body(frame, inner, state, confirm);
}

fn render_modal_body(
    frame: &mut Frame<'_>,
    inner: Rect,
    state: &AppState,
    confirm: &DeleteConfirmState,
) {
    let theme = &state.theme;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // prompt
            Constraint::Length(1), // spacing
            Constraint::Min(1),    // preview
            Constraint::Length(1), // spacing
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("delete_confirm.prompt").into_owned(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ))),
        chunks[0],
    );

    let max_preview = usize::from(chunks[2].width).saturating_sub(4);
    let snippet = truncate_to_width(&confirm.preview, max_preview);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("▎ ", Style::default().fg(theme.error)),
            Span::styled(snippet, Style::default().fg(theme.text_muted)),
        ]))
        .wrap(Wrap { trim: false }),
        chunks[2],
    );

    let confirm_label = t!("delete_confirm.confirm").into_owned();
    render_confirm_footer(
        frame,
        chunks[4],
        state,
        ConfirmFooterSpec {
            confirm_label: &confirm_label,
            confirm_color: theme.error,
            mode: ConfirmFooterMode::Confirm,
        },
    );
}

/// Parameters for [`render_text_confirm_modal`].
pub(super) struct TextConfirmModalSpec<'a> {
    pub(super) size: (u16, u16),
    pub(super) title: &'a str,
    pub(super) body: &'a str,
    pub(super) confirm_label: &'a str,
    pub(super) border_color: Color,
    pub(super) confirm_color: Color,
}

/// Renders a centered bold-body confirmation modal with dynamic cancel/confirm footer buttons.
pub(super) fn render_text_confirm_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &TextConfirmModalSpec<'_>,
) {
    let inner = render_confirm_modal_frame(
        frame,
        area,
        state,
        ModalFrameSpec {
            size: spec.size,
            padding: Padding::new(2, 2, 1, 0),
            title: spec.title,
            border_style: Some(Style::default().fg(spec.border_color)),
        },
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(2),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            spec.body,
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        )))
        .wrap(Wrap { trim: false }),
        chunks[0],
    );
    render_confirm_footer(
        frame,
        chunks[2],
        state,
        ConfirmFooterSpec {
            confirm_label: spec.confirm_label,
            confirm_color: spec.confirm_color,
            mode: ConfirmFooterMode::Confirm,
        },
    );
}

/// Key resolution mode for [`render_confirm_footer`].
#[derive(Clone, Copy)]
pub(super) enum ConfirmFooterMode {
    /// Non-text confirmation dialog (accepts all `Confirm`/`Cancel` bindings, including bare keys).
    Confirm,
    /// Text-input form modal (skips bare printable `Confirm`/`Cancel` bindings that type into inputs).
    TextInput,
}

/// Parameters for [`render_confirm_footer`].
#[derive(Clone, Copy)]
pub(super) struct ConfirmFooterSpec<'a> {
    pub(super) confirm_label: &'a str,
    pub(super) confirm_color: Color,
    pub(super) mode: ConfirmFooterMode,
}

/// Renders a text-input form modal footer, skipping bare printable confirm/cancel bindings.
pub(super) fn render_form_confirm_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm_label: &str,
    confirm_color: Color,
) {
    render_confirm_footer(
        frame,
        area,
        state,
        ConfirmFooterSpec {
            confirm_label,
            confirm_color,
            mode: ConfirmFooterMode::TextInput,
        },
    );
}

/// Renders a confirmation modal footer with dynamically resolved cancel/confirm keys and records hit regions.
pub(super) fn render_confirm_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: ConfirmFooterSpec<'_>,
) {
    let theme = &state.theme;
    let cancel_label = t!("switcher.cancel").into_owned();
    let common = &state.keymap.common;
    let (cancel_key, confirm_key) = match spec.mode {
        ConfirmFooterMode::Confirm => (modal_cancel_key(common), modal_confirm_key(common)),
        ConfirmFooterMode::TextInput => (
            modal_filterable_cancel_key(common),
            modal_filterable_confirm_key(common),
        ),
    };
    let mut spans = vec![Span::raw(" ")];
    let mut cursor_x = area.x.saturating_add(1);

    let cancel_styles = (
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
        Style::default().fg(theme.text_muted),
    );
    let (cancel_rect, next_x) = push_confirm_button(
        &mut spans,
        (cursor_x, area),
        (cancel_key.as_deref(), &cancel_label),
        cancel_styles,
    );
    cursor_x = next_x.saturating_add(2);
    spans.push(Span::raw("  "));

    let confirm_style = Style::default()
        .fg(spec.confirm_color)
        .add_modifier(Modifier::BOLD);
    let (confirm_rect, _) = push_confirm_button(
        &mut spans,
        (cursor_x, area),
        (confirm_key.as_deref(), spec.confirm_label),
        (confirm_style, confirm_style),
    );

    let mut regions = state.layout.get();
    regions.modal_cancel_btn = cancel_rect;
    regions.modal_confirm_btn = confirm_rect;
    state.layout.set(regions);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn push_confirm_button(
    spans: &mut Vec<Span<'static>>,
    (cursor_x, area): (u16, Rect),
    (key, label): (Option<&str>, &str),
    (key_style, label_style): (Style, Style),
) -> (Rect, u16) {
    let width = if let Some(key) = key {
        let keycap = format!("[{key}]");
        let text = format!(" {label}");
        let w = Span::raw(&keycap).width() + Span::raw(&text).width();
        spans.push(Span::styled(keycap, key_style));
        spans.push(Span::styled(text, label_style));
        w
    } else {
        let text = label.to_owned();
        let w = Span::raw(&text).width();
        spans.push(Span::styled(text, label_style));
        w
    };
    let w = u16::try_from(width).unwrap_or(u16::MAX);
    let rect = Rect::new(
        cursor_x,
        area.y,
        w.min(area.right().saturating_sub(cursor_x)),
        1,
    );
    (rect, cursor_x.saturating_add(w))
}
