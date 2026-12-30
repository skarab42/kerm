//! Centered modal for creating a new public or private channel (`/channel create`).

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::channel_lifecycle::slugify_channel_name;
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, InputBoxProps, render_input_box, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::delete_confirm::{
    render_accent_modal_frame, render_form_confirm_footer, render_modal_feedback,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, CreateChannelField, CreateChannelModalState},
};

/// Renders the Create Channel modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &CreateChannelModalState,
) {
    let title = t!("channel_create.title").into_owned();
    let confirm_label = t!("channel_create.confirm").into_owned();
    let height = 17 + u16::from(state.theme.has_elevated_surface());
    let inner = render_accent_modal_frame(frame, area, state, (60, height), &title);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // type radio selector
            Constraint::Length(3), // display name input
            Constraint::Length(1), // live derived slug hint
            Constraint::Length(3), // purpose input
            Constraint::Length(3), // header input
            Constraint::Min(2),    // error / spinner / hint
            Constraint::Length(1), // footer buttons
        ])
        .split(inner);

    render_kind_radio(frame, chunks[0], state, modal);
    render_field_inputs(frame, &chunks, state, modal);
    let slug_prefix = format!(" {} ", t!("channel_create.slug_label"));
    let slug_empty = t!("channel_create.slug_empty");
    render_slug_preview(
        frame,
        chunks[2],
        state,
        (&slug_prefix, &modal.display_name, &slug_empty),
    );

    let submitting_label = t!("channel_create.submitting").into_owned();
    let nav_hint = build_nav_hint(state);
    render_modal_feedback(
        frame,
        chunks[5],
        state,
        (modal.submitting, &submitting_label),
        (modal.error.as_deref(), nav_hint.as_deref()),
    );
    render_form_confirm_footer(frame, chunks[6], state, &confirm_label, state.theme.accent);
}

fn build_nav_hint(state: &AppState) -> Option<String> {
    let global = &state.keymap.common.global;
    let mut parts = Vec::with_capacity(2);
    if let Some(key) = global.primary_key(CommonGlobalAction::FocusNext) {
        parts.push(t!("channel_create.nav_next", key = key.as_str()).into_owned());
    }
    if let Some(key) = global.primary_key(CommonGlobalAction::FocusPrev) {
        parts.push(t!("channel_create.nav_prev", key = key.as_str()).into_owned());
    }
    (!parts.is_empty()).then(|| parts.join("   "))
}

fn render_kind_radio(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &CreateChannelModalState,
) {
    let theme = &state.theme;
    let focused = !modal.submitting && modal.focus == CreateChannelField::Kind;
    let is_public = modal.kind != ChannelType::Private;
    let label_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let mut spans = vec![
        Span::styled(format!("{} ", t!("channel_create.kind_label")), label_style),
        radio_option_span(
            is_public,
            focused,
            "#",
            &t!("channel_create.kind_public"),
            theme,
        ),
        Span::raw("   "),
        radio_option_span(
            !is_public,
            focused,
            "🔒",
            &t!("channel_create.kind_private"),
            theme,
        ),
    ];
    if focused
        && let Some(toggle_key) = state
            .keymap
            .common
            .modal
            .primary_key(CommonModalAction::Toggle)
    {
        spans.push(Span::styled(
            format!("  {toggle_key}"),
            Style::default().fg(theme.accent_secondary),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn radio_option_span(
    selected: bool,
    focused: bool,
    glyph: &str,
    label: &str,
    theme: &kerm_tui::Theme,
) -> Span<'static> {
    let dot = if selected { "●" } else { " " };
    let style = if selected {
        Style::default()
            .fg(if focused { theme.accent } else { theme.text })
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    Span::styled(format!("({dot}) {glyph} {label}"), style)
}

fn render_field_inputs(
    frame: &mut Frame<'_>,
    chunks: &[Rect],
    state: &AppState,
    modal: &CreateChannelModalState,
) {
    let theme = &state.theme;
    let name_label = t!("channel_create.name_label").into_owned();
    let name_placeholder = t!("channel_create.name_placeholder").into_owned();
    render_input_box(
        frame,
        chunks[1],
        &InputBoxProps {
            label: &name_label,
            value: &modal.display_name,
            placeholder: &name_placeholder,
            focused: !modal.submitting && modal.focus == CreateChannelField::DisplayName,
            masked: false,
        },
        theme,
    );

    let purpose_label = t!("channel_create.purpose_label").into_owned();
    let purpose_placeholder = t!("channel_create.purpose_placeholder").into_owned();
    render_input_box(
        frame,
        chunks[3],
        &InputBoxProps {
            label: &purpose_label,
            value: &modal.purpose,
            placeholder: &purpose_placeholder,
            focused: !modal.submitting && modal.focus == CreateChannelField::Purpose,
            masked: false,
        },
        theme,
    );

    let header_label = t!("channel_create.header_label").into_owned();
    let header_placeholder = t!("channel_create.header_placeholder").into_owned();
    render_input_box(
        frame,
        chunks[4],
        &InputBoxProps {
            label: &header_label,
            value: &modal.header,
            placeholder: &header_placeholder,
            focused: !modal.submitting && modal.focus == CreateChannelField::Header,
            masked: false,
        },
        theme,
    );
}

pub(super) fn render_slug_preview(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (prefix, display_name, empty_label): (&str, &str, &str),
) {
    let theme = &state.theme;
    let derived = slugify_channel_name(display_name);
    let prefix_w = Span::raw(prefix).width();
    let budget = usize::from(area.width).saturating_sub(prefix_w);
    let slug_text = if derived.is_empty() {
        truncate_to_width(empty_label, budget)
    } else {
        truncate_to_width(&sanitize_terminal_text(&derived), budget)
    };
    let line = Line::from(vec![
        Span::styled(prefix.to_owned(), Style::default().fg(theme.text_muted)),
        Span::styled(
            slug_text,
            Style::default().fg(if derived.is_empty() {
                theme.text_muted
            } else {
                theme.accent_secondary
            }),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}
