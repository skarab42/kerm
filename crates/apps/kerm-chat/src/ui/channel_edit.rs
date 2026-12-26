//! Centered modal for editing a channel's display name, header, or purpose
//! (`/rename`, `/header`, `/purpose`).

use kerm_chat_core::channel_lifecycle::ChannelEditField;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::delete_confirm;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEditModalState},
};

struct EditFieldSpec {
    title: &'static str,
    label: &'static str,
    placeholder: &'static str,
    allow_clear: bool,
}

const fn edit_field_spec(field: ChannelEditField) -> EditFieldSpec {
    let prefix = match field {
        ChannelEditField::DisplayName => (
            "channel_edit.rename_title",
            "channel_edit.rename_label",
            "channel_edit.rename_placeholder",
            false,
        ),
        ChannelEditField::Header => (
            "channel_edit.header_title",
            "channel_edit.header_label",
            "channel_edit.header_placeholder",
            true,
        ),
        ChannelEditField::Purpose => (
            "channel_edit.purpose_title",
            "channel_edit.purpose_label",
            "channel_edit.purpose_placeholder",
            true,
        ),
    };
    EditFieldSpec {
        title: prefix.0,
        label: prefix.1,
        placeholder: prefix.2,
        allow_clear: prefix.3,
    }
}

/// Renders the Edit Channel metadata modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelEditModalState,
) {
    let spec = edit_field_spec(modal.field);
    let (title, label, placeholder) = (t!(spec.title), t!(spec.label), t!(spec.placeholder));
    let confirm_label = t!("channel_edit.confirm");
    let inner = delete_confirm::render_accent_modal_frame(frame, area, state, (58, 11), &title);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Min(2),
            Constraint::Length(1),
        ])
        .split(inner);

    render_target_line(frame, chunks[0], state, "#", &modal.channel_label);
    kerm_tui::render_input_box(
        frame,
        chunks[1],
        &kerm_tui::InputBoxProps {
            label: &label,
            value: &modal.input,
            placeholder: &placeholder,
            focused: !modal.submitting,
            masked: false,
        },
        &state.theme,
    );

    let submitting_label = t!("channel_edit.submitting");
    let clear_hint = spec.allow_clear.then(|| t!("channel_edit.clear_hint"));
    delete_confirm::render_modal_feedback(
        frame,
        chunks[2],
        state,
        (modal.submitting, &submitting_label),
        (modal.error.as_deref(), clear_hint.as_deref()),
    );
    delete_confirm::render_form_confirm_footer(
        frame,
        chunks[3],
        state,
        &confirm_label,
        state.theme.accent,
    );
}

pub(super) fn render_target_line(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    prefix: &str,
    label: &str,
) {
    let safe_label = sanitize_terminal_text(label);
    let target_text = kerm_tui::truncate_to_width(
        &format!("{prefix}{safe_label}"),
        usize::from(area.width).saturating_sub(1),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {target_text}"),
            Style::default()
                .fg(state.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ))),
        area,
    );
}
