//! Centered confirmation modal for deleting an own post (`d`).

use kerm_tui::{ModalFrameSpec, render_modal_frame_with_padding};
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
        let spinner = super::spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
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
    render_confirm_footer(frame, chunks[4], state, &confirm_label, theme.error);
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

/// Renders a centered bold-body confirmation modal with standard `[Esc]` / `[↵]` footer buttons.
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
        spec.confirm_label,
        spec.confirm_color,
    );
}

/// Renders a `[Esc] Cancel  [↵] <confirm>` confirmation modal footer and records hit regions.
pub(super) fn render_confirm_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &str,
    confirm_color: Color,
) {
    let theme = &state.theme;
    let cancel = t!("switcher.cancel").into_owned();
    let cancel_w = u16::try_from(Span::raw(&cancel).width() + 6).unwrap_or(0);
    let confirm_w = u16::try_from(Span::raw(confirm).width() + 4).unwrap_or(0);
    let mut regions = state.layout.get();
    regions.modal_cancel_btn = Rect::new(area.x.saturating_add(1), area.y, cancel_w, 1);
    regions.modal_confirm_btn = Rect::new(
        area.x.saturating_add(1 + cancel_w + 2),
        area.y,
        confirm_w,
        1,
    );
    state.layout.set(regions);

    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            "[Esc]",
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {cancel}  "),
            Style::default().fg(theme.text_muted),
        ),
        Span::styled(
            "[↵]",
            Style::default()
                .fg(confirm_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {confirm}"),
            Style::default()
                .fg(confirm_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}
