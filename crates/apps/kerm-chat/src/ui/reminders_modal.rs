//! Centered frameless surface-elevated active message reminders modal (`/reminders`).

use kerm_chat_core::reminders::ReminderEntry;
use kerm_tui::truncate_to_width;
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
    keymap::ChatMessagesAction,
    state::{AppState, RemindersModalState},
};

const REMINDERS_FOOTER: &[(FooterKey, &str)] = &[
    (FooterKey::NavUd, "reminders.footer_select"),
    (FooterKey::RemindersOpen, "reminders.footer_open"),
    (FooterKey::RemindersDelete, "reminders.footer_cancel"),
    (FooterKey::Cancel, "help_modal.close"),
];

/// Renders the centered active reminders modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &RemindersModalState,
) {
    let title = if !modal.loading && !modal.entries.is_empty() {
        t!("reminders.modal_title_count", count = modal.entries.len()).into_owned()
    } else {
        t!("reminders.modal_title").into_owned()
    };
    let loading_label = t!("reminders.loading");
    let empty_label = state
        .keymap
        .messages
        .primary_key(ChatMessagesAction::Remind)
        .map_or_else(
            || t!("reminders.empty_hint_no_key").into_owned(),
            |key| t!("reminders.empty_hint", key = key.as_str()).into_owned(),
        );
    let spec = TwoLineListModalSpec {
        title: &title,
        loading: modal.loading,
        loading_label: &loading_label,
        empty_label: &empty_label,
        center_empty: false,
        error: modal.error.as_deref(),
        items: &modal.entries,
        selected: modal.selected,
        footer: REMINDERS_FOOTER,
    };
    render_two_line_list_modal(
        frame,
        area,
        state,
        &spec,
        |lines, entry, selected, width| {
            let is_deleting = modal.deleting_id == Some(entry.id);
            append_reminder_item(lines, entry, (selected, is_deleting), width, state);
        },
    );
}

fn append_reminder_item(
    out: &mut Vec<Line<'static>>,
    entry: &ReminderEntry,
    (selected, deleting): (bool, bool),
    width: usize,
    state: &AppState,
) {
    let budget = width.saturating_sub(2);
    let header = truncate_to_width(&build_reminder_header(entry, deleting, state), budget);
    let (preview, is_unavailable) = entry.post.as_ref().map_or_else(
        || {
            (
                truncate_to_width(&t!("reminders.post_unavailable_inline"), budget),
                true,
            )
        },
        |post| {
            (
                truncate_to_width(&format_post_body_preview(post), budget),
                false,
            )
        },
    );
    append_two_line_modal_row(
        out,
        header,
        preview,
        (selected, is_unavailable),
        &state.theme,
    );
}

fn build_reminder_header(entry: &ReminderEntry, deleting: bool, state: &AppState) -> String {
    let due = entry
        .planned_at_ms
        .and_then(|ms| u64::try_from(ms).ok())
        .map_or_else(
            || sanitize_terminal_text(&entry.planned_at_raw),
            format_scheduled_timestamp,
        );
    let mut parts = vec![due];
    if let Some(post) = &entry.post {
        let channel = sanitize_terminal_text(&state.channel_display_target(post.channel_id));
        if !channel.is_empty() {
            parts.push(channel);
        }
        let author = resolve_author(post, state).name;
        if !author.is_empty() {
            parts.push(author);
        }
    }
    let mut header = parts.join("  ·  ");
    if deleting {
        header.push_str("  ");
        header.push_str(state.spinner_glyph());
    }
    header
}
