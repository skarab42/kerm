//! Centered frameless surface-elevated modals for creating, renaming, and deleting custom sidebar categories.

use kerm_tui::{InputBoxProps, render_input_box};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
};
use rust_i18n::t;

use super::delete_confirm::{
    TextConfirmModalSpec, render_accent_modal_frame, render_form_confirm_footer,
    render_modal_feedback, render_text_confirm_modal,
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
    let inner = render_accent_modal_frame(frame, area, state, (56, 10), &title);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // frameless input box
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

    let submitting_label = t!("category_crud.submitting").into_owned();
    let hint = modal.text().is_empty().then_some(placeholder.as_str());
    render_modal_feedback(
        frame,
        chunks[1],
        state,
        (modal.submitting, &submitting_label),
        (modal.error.as_deref(), hint),
    );
    render_form_confirm_footer(frame, chunks[2], state, &confirm_label, state.theme.accent);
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
