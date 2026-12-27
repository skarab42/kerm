//! Centered modal for converting a group message into a private channel (`/channel convert`).

use kerm_tui::{InputBoxProps, render_input_box};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
};
use rust_i18n::t;

use super::{
    channel_create::render_slug_preview,
    channel_edit::render_target_line,
    delete_confirm::{
        render_accent_modal_frame, render_form_confirm_footer, render_modal_feedback,
    },
};
use crate::state::{AppState, ConvertGmModalState};

/// Renders the Convert Group Message to Private Channel modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ConvertGmModalState,
) {
    let title = t!("channel_convert.title").into_owned();
    let confirm_label = t!("channel_convert.confirm").into_owned();
    let inner = render_accent_modal_frame(frame, area, state, (58, 12), &title);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // target GM label
            Constraint::Length(3), // display name input
            Constraint::Length(1), // live URL slug preview
            Constraint::Min(2),    // spinner / error / info hint
            Constraint::Length(1), // footer buttons
        ])
        .split(inner);

    render_target_line(frame, chunks[0], state, "👥 ", &modal.gm_label);

    let name_label = t!("channel_convert.name_label").into_owned();
    let name_placeholder = t!("channel_convert.name_placeholder").into_owned();
    render_input_box(
        frame,
        chunks[1],
        &InputBoxProps {
            label: &name_label,
            value: &modal.display_name,
            placeholder: &name_placeholder,
            focused: !modal.submitting,
            masked: false,
        },
        &state.theme,
    );

    let slug_prefix = format!(" {} 🔒 ", t!("channel_convert.slug_label"));
    let slug_empty = t!("channel_convert.slug_empty");
    render_slug_preview(
        frame,
        chunks[2],
        state,
        (&slug_prefix, &modal.display_name, &slug_empty),
    );

    let submitting_label = t!("channel_convert.submitting").into_owned();
    let info_hint = t!("channel_convert.info_hint").into_owned();
    render_modal_feedback(
        frame,
        chunks[3],
        state,
        (modal.submitting, &submitting_label),
        (modal.error.as_deref(), Some(info_hint.as_str())),
    );
    render_form_confirm_footer(frame, chunks[4], state, &confirm_label, state.theme.accent);
}
