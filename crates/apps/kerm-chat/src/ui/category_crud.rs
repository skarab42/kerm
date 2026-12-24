//! Centered rounded modals for creating, renaming, and deleting custom sidebar categories.

use kerm_tui::{InputBoxProps, ModalFrameSpec, render_input_box};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    delete_confirm::{
        TextConfirmModalSpec, render_confirm_footer, render_confirm_modal_frame,
        render_text_confirm_modal,
    },
    spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, CategoryDeleteConfirmState, CategoryInputModalState, CategoryInputMode},
};

/// Renders the Create / Rename custom category input modal centered over `area`.
pub(super) fn render_input(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &CategoryInputModalState,
) {
    let (title, confirm_label) = match modal.mode {
        CategoryInputMode::Create => (
            t!("category_crud.create_title").into_owned(),
            t!("category_crud.create_confirm").into_owned(),
        ),
        CategoryInputMode::Rename { .. } => (
            t!("category_crud.rename_title").into_owned(),
            t!("category_crud.rename_confirm").into_owned(),
        ),
    };
    let modal_w = 56.min(area.width.saturating_sub(2));
    let modal_h = 10.min(area.height.saturating_sub(2));
    let inner = render_confirm_modal_frame(
        frame,
        area,
        state,
        ModalFrameSpec {
            size: (modal_w, modal_h),
            padding: Padding::new(2, 2, 1, 0),
            title: &title,
            border_style: Some(Style::default().fg(state.theme.accent)),
        },
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // rounded input box
            Constraint::Min(2),    // inline error / submitting / placeholder hint
            Constraint::Length(1), // footer buttons
        ])
        .split(inner);

    let label = t!("category_crud.input_label").into_owned();
    let placeholder = t!("category_crud.placeholder").into_owned();
    render_input_box(
        frame,
        chunks[0],
        &InputBoxProps {
            label: &label,
            value: modal.text(),
            placeholder: &placeholder,
            focused: !modal.submitting,
            masked: false,
        },
        &state.theme,
    );

    render_feedback(frame, chunks[1], state, modal, &placeholder);
    render_confirm_footer(frame, chunks[2], state, &confirm_label, state.theme.accent);
}

fn render_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &CategoryInputModalState,
    placeholder: &str,
) {
    let theme = &state.theme;
    let line = if modal.submitting {
        let spinner = spinner_glyph(state.spinner_frame);
        Line::from(Span::styled(
            format!(" {spinner} {}", t!("category_crud.submitting")),
            Style::default().fg(theme.accent_secondary),
        ))
    } else if let Some(err) = &modal.error {
        let safe = sanitize_terminal_text(err);
        Line::from(Span::styled(
            format!(" {safe}"),
            Style::default().fg(theme.error),
        ))
    } else if modal.text().is_empty() {
        Line::from(Span::styled(
            format!(" {placeholder}"),
            Style::default().fg(theme.text_muted),
        ))
    } else {
        Line::default()
    };
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
}

/// Renders the Delete custom category confirmation modal centered over `area`.
pub(super) fn render_delete_confirm(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &CategoryDeleteConfirmState,
) {
    let title = t!("category_crud.delete_title").into_owned();
    let safe_name = sanitize_terminal_text(&confirm.display_name);
    let body = t!("category_crud.delete_body", name = safe_name.as_str()).into_owned();
    let confirm_label = t!("category_crud.delete_confirm").into_owned();
    render_text_confirm_modal(
        frame,
        area,
        state,
        &TextConfirmModalSpec {
            size: (58, 10),
            title: &title,
            body: &body,
            confirm_label: &confirm_label,
            border_color: state.theme.error,
            confirm_color: state.theme.error,
        },
    );
}
