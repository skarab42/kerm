//! Centered frameless surface-elevated channel Pinned Posts modal (`/pins`, `/pinned`, `Alt+p`).

use kerm_chat_api::models::post::Post;
use kerm_tui::{KeymapPreset, truncate_to_width};
use ratatui::{Frame, layout::Rect, text::Line};
use rust_i18n::t;

use super::{
    help_bar::FooterKey,
    message_item::resolve_author,
    two_line_modal::{TwoLineListModalSpec, append_two_line_modal_row, render_two_line_list_modal},
};
use crate::{
    action::format_post_body_preview,
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    state::{AppState, PinnedModalState},
};

const PINNED_FOOTER_DEFAULT: &[(FooterKey, &str)] = &[
    (FooterKey::ConfirmOr("g"), "pinned.footer_jump"),
    (FooterKey::Lit("P/d"), "pinned.footer_unpin"),
    (FooterKey::NavUd, "pinned.footer_navigate"),
    (FooterKey::Cancel, "help_modal.close"),
];

const PINNED_FOOTER_VIM: &[(FooterKey, &str)] = &[
    (FooterKey::Confirm, "pinned.footer_jump"),
    (FooterKey::Lit("P/d"), "pinned.footer_unpin"),
    (FooterKey::NavUd, "pinned.footer_navigate"),
    (FooterKey::Cancel, "help_modal.close"),
];

/// Renders the centered channel Pinned Posts modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &PinnedModalState,
) {
    let title = build_modal_title(modal);
    let loading_label = t!("pinned.loading");
    let empty_label = t!("pinned.empty");
    let footer = if state.keymap.preset == KeymapPreset::Vim {
        PINNED_FOOTER_VIM
    } else {
        PINNED_FOOTER_DEFAULT
    };
    let spec = TwoLineListModalSpec {
        title: &title,
        loading: modal.loading,
        loading_label: &loading_label,
        empty_label: &empty_label,
        center_empty: true,
        error: modal.error.as_deref(),
        items: &modal.posts,
        selected: modal.selected,
        footer,
    };
    render_two_line_list_modal(frame, area, state, &spec, |lines, post, selected, width| {
        append_pinned_item(lines, post, selected, width, state);
    });
}

fn build_modal_title(modal: &PinnedModalState) -> String {
    let channel = sanitize_terminal_text(&modal.channel_label);
    let count = modal.posts.len();
    match (channel.is_empty(), modal.loading) {
        (true, true) => t!("pinned.modal_title_plain").into_owned(),
        (true, false) => t!("pinned.modal_title_plain_count", count = count).into_owned(),
        (false, true) => t!("pinned.modal_title", channel = channel.as_str()).into_owned(),
        (false, false) => t!(
            "pinned.modal_title_count",
            channel = channel.as_str(),
            count = count
        )
        .into_owned(),
    }
}

fn append_pinned_item(
    out: &mut Vec<Line<'static>>,
    post: &Post,
    selected: bool,
    width: usize,
    state: &AppState,
) {
    let budget = width.saturating_sub(2);
    let author = resolve_author(post, state).name;
    let timestamp = format_scheduled_timestamp(post.create_at);
    let thread_cue = if post.root_id.is_some() { " ↳" } else { "" };
    let header = truncate_to_width(&format!("{author} · {timestamp}{thread_cue}"), budget);
    let preview = truncate_to_width(&format_post_body_preview(post), budget);
    append_two_line_modal_row(out, header, preview, (selected, false), &state.theme);
}
