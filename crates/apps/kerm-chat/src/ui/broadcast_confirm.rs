//! Centered confirmation modal before notifying a large channel (`@all`/`@channel`/`@here`).

use kerm_chat_core::domain::format_channel_target;
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::delete_confirm::{TextConfirmModalSpec, render_text_confirm_modal};
use crate::{
    action::format_broadcast_mentions,
    state::{AppState, BroadcastConfirmState},
};

/// Renders the large-channel broadcast mention confirmation modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &BroadcastConfirmState,
) {
    let title = t!("broadcast_confirm.title");
    let mentions = format_broadcast_mentions(&confirm.mentions);
    let channel = format_channel_target(confirm.channel_kind, &confirm.channel_name);
    let body = t!(
        "broadcast_confirm.body",
        mentions = mentions,
        count = confirm.member_count,
        channel = channel,
    );
    let confirm_label = t!("broadcast_confirm.confirm");
    render_text_confirm_modal(
        frame,
        area,
        state,
        &TextConfirmModalSpec {
            size: (58, 9),
            title: &title,
            body: &body,
            confirm_label: &confirm_label,
            border_color: state.theme.status_away,
            confirm_color: state.theme.accent,
        },
    );
}
