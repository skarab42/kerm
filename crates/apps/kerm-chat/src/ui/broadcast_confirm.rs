//! Centered confirmation modal before notifying a large channel (`@all`/`@channel`/`@here`).

use kerm_chat_core::domain::format_channel_target;
use kerm_tui::ModalFrameSpec;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::delete_confirm::{render_confirm_footer, render_confirm_modal_frame};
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
    let theme = &state.theme;
    let title = t!("broadcast_confirm.title");
    let inner = render_confirm_modal_frame(
        frame,
        area,
        state,
        ModalFrameSpec {
            size: (58, 9),
            padding: Padding::new(2, 2, 1, 0),
            title: &title,
            border_style: Some(Style::default().fg(theme.status_away)),
        },
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(2),    // warning body
            Constraint::Length(1), // spacing
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    let mentions = format_broadcast_mentions(&confirm.mentions);
    let channel = format_channel_target(confirm.channel_kind, &confirm.channel_name);
    let body = t!(
        "broadcast_confirm.body",
        mentions = mentions,
        count = confirm.member_count,
        channel = channel,
    )
    .into_owned();

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            body,
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )))
        .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let confirm_label = t!("broadcast_confirm.confirm").into_owned();
    render_confirm_footer(frame, chunks[2], state, &confirm_label, theme.accent);
}
