//! Centered confirmation modals for archiving a channel (`/archive`) and converting
//! public ↔ private visibility (`/privacy`).

use kerm_chat_api::models::channel::ChannelType;
use ratatui::{Frame, layout::Rect, style::Color};
use rust_i18n::t;

use super::delete_confirm::{TextConfirmModalSpec, render_text_confirm_modal};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelArchiveConfirmState, ChannelPrivacyConfirmState},
};

/// Renders the archive-channel confirmation modal centered over `area`.
pub(super) fn render_archive_confirm(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &ChannelArchiveConfirmState,
) {
    let safe_name = sanitize_terminal_text(&confirm.channel_label);
    let labels = (
        t!("channel_archive.title").into_owned(),
        t!("channel_archive.body", name = safe_name.as_str()).into_owned(),
        t!("channel_archive.confirm").into_owned(),
    );
    render_channel_confirm(frame, area, state, &labels, state.theme.error);
}

/// Renders the public ↔ private channel conversion confirmation modal centered over `area`.
pub(super) fn render_privacy_confirm(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &ChannelPrivacyConfirmState,
) {
    let safe_name = sanitize_terminal_text(&confirm.channel_label);
    let labels = match confirm.target_privacy {
        ChannelType::Private => (
            t!("channel_privacy.to_private_title").into_owned(),
            t!("channel_privacy.to_private_body", name = safe_name.as_str()).into_owned(),
            t!("channel_privacy.to_private_confirm").into_owned(),
        ),
        _ => (
            t!("channel_privacy.to_public_title").into_owned(),
            t!("channel_privacy.to_public_body", name = safe_name.as_str()).into_owned(),
            t!("channel_privacy.to_public_confirm").into_owned(),
        ),
    };
    render_channel_confirm(frame, area, state, &labels, state.theme.accent);
}

fn render_channel_confirm(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (title, body, confirm_label): &(String, String, String),
    color: Color,
) {
    render_text_confirm_modal(
        frame,
        area,
        state,
        &TextConfirmModalSpec {
            size: (58, 10),
            title,
            body,
            confirm_label,
            border_color: color,
            confirm_color: color,
        },
    );
}
