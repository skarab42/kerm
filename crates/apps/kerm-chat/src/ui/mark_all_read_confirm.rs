//! Centered confirmation modal for marking all unread channels and threads as read (`Alt+Esc`).

use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::delete_confirm::{TextConfirmModalSpec, render_text_confirm_modal};
use crate::state::{AppState, MarkAllReadConfirmState};

/// Renders the mark-all-read confirmation modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &MarkAllReadConfirmState,
) {
    let title = t!("mark_all_read.title");
    let body = confirm_body_text(confirm);
    let confirm_label = t!("mark_all_read.confirm");
    render_text_confirm_modal(
        frame,
        area,
        state,
        &TextConfirmModalSpec {
            size: (56, 9),
            title: &title,
            body: &body,
            confirm_label: &confirm_label,
            border_color: state.theme.accent,
            confirm_color: state.theme.accent,
        },
    );
}

fn confirm_body_text(confirm: &MarkAllReadConfirmState) -> String {
    match (confirm.channel_ids.len(), confirm.include_threads) {
        (0, true) => t!("mark_all_read.body_threads_only").into_owned(),
        (1, false) => t!("mark_all_read.body_channel_one").into_owned(),
        (1, true) => t!("mark_all_read.body_channel_and_threads").into_owned(),
        (count, false) => t!("mark_all_read.body_channels_many", count = count).into_owned(),
        (count, true) => t!("mark_all_read.body_channels_and_threads", count = count).into_owned(),
    }
}
