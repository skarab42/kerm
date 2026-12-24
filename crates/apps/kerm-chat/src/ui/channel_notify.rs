//! Centered per-channel notification preferences modal (`/notify channel`, sidebar `n`).

use kerm_chat_api::{ChannelAutoFollowThreads, ChannelMarkUnread, ChannelNotifyProps};
use kerm_tui::{
    Theme, render_horizontal_divider, render_modal_frame, sanitize_terminal_text, spinner_glyph,
    truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::render_modal_footer;
use crate::state::{AppState, ChannelNotifyState};

const MODAL_WIDTH: u16 = 60;
const MODAL_HEIGHT: u16 = 16;

/// Renders [`Overlay::ChannelNotify`] centered over `area` and records hit-testing regions.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelNotifyState,
) {
    let outer_w = area.width.min(MODAL_WIDTH);
    let clean_channel = sanitize_terminal_text(&modal.channel_label);
    let raw_title = t!("channel_notify.title", channel = clean_channel.as_str()).into_owned();
    let title = truncate_to_width(&raw_title, usize::from(outer_w.saturating_sub(6)));

    let shell = render_modal_frame(
        frame,
        area,
        (MODAL_WIDTH, MODAL_HEIGHT),
        &title,
        &state.theme,
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(7), // 7 preference rows
            Constraint::Length(1), // breathing space
            Constraint::Length(2), // saving / error / category-muted hint
            Constraint::Length(1), // divider
            Constraint::Length(1), // footer key hints
        ])
        .split(shell.inner);

    render_preference_rows(frame, chunks[0], modal, &state.theme);
    render_status_area(frame, chunks[2], modal, state);
    render_horizontal_divider(frame, chunks[3], &state.theme, false);

    let nav = t!("help.nav").into_owned();
    let change = t!("channel_notify.action_change").into_owned();
    let save = t!("help.save").into_owned();
    let close = t!("help_modal.close").into_owned();
    let footer = [
        ("↑↓", nav.as_str()),
        ("←/→", change.as_str()),
        ("↵", save.as_str()),
        ("Esc", close.as_str()),
    ];
    let mut regions = state.layout.get();
    regions.overlay_modal = shell.outer;
    regions.overlay_list = chunks[0];
    regions.overlay_list_offset = 0;
    state.layout.set(regions);
    render_modal_footer(frame, chunks[4], &footer, state);
}

fn render_preference_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &ChannelNotifyState,
    theme: &Theme,
) {
    let rows = preference_rows(modal.props);
    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = rows
        .into_iter()
        .enumerate()
        .map(|(idx, (label, value))| {
            let selected = idx == modal.selected;
            build_row_line(&label, &value, (selected, modal.saving), width, theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn build_row_line(
    label: &str,
    value: &str,
    (selected, saving): (bool, bool),
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let value_str = if selected && !saving {
        format!("◂ {value} ▸")
    } else {
        format!("  {value}  ")
    };
    let val_w = Span::raw(&value_str).width();
    let label_budget = width.saturating_sub(val_w + 3);
    let trimmed_label = truncate_to_width(label, label_budget);
    let gap = width
        .saturating_sub(2 + Span::raw(&trimmed_label).width() + val_w)
        .max(1);

    let (marker, label_style, value_style) = if selected && !saving {
        (
            "▸ ",
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else if saving {
        (
            if selected { "▸ " } else { "  " },
            Style::default().fg(theme.text_muted),
            Style::default().fg(theme.text_muted),
        )
    } else {
        (
            "  ",
            Style::default().fg(theme.text),
            Style::default().fg(theme.text_muted),
        )
    };
    let marker_style = if selected && !saving {
        Style::default().fg(theme.accent)
    } else {
        Style::default().fg(theme.text_muted)
    };

    Line::from(vec![
        Span::styled(marker, marker_style),
        Span::styled(trimmed_label, label_style),
        Span::raw(" ".repeat(gap)),
        Span::styled(value_str, value_style),
    ])
}

fn render_status_area(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &ChannelNotifyState,
    state: &AppState,
) {
    let theme = &state.theme;
    let line = if modal.saving {
        let text = format!(
            "{} {}",
            spinner_glyph(state.spinner_frame),
            t!("channel_notify.saving")
        );
        Line::from(Span::styled(
            text,
            Style::default().fg(theme.accent_secondary),
        ))
    } else if let Some(err) = &modal.error {
        Line::from(Span::styled(
            sanitize_terminal_text(err),
            Style::default().fg(theme.error),
        ))
    } else if let Some(cat) = &modal.muted_by_category {
        let clean = sanitize_terminal_text(cat);
        let hint = t!(
            "channel_notify.muted_by_category_hint",
            category = clean.as_str()
        )
        .into_owned();
        Line::from(Span::styled(hint, Style::default().fg(theme.text_muted)))
    } else {
        return;
    };
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: true }), area);
}

const LEVEL_KEYS: [&str; 4] = [
    "channel_notify.val_default",
    "channel_notify.val_all",
    "channel_notify.val_mention",
    "channel_notify.val_none",
];

const THREAD_KEYS: [&str; 2] = ["channel_notify.val_threads_all", "channel_notify.val_none"];

const IGNORE_KEYS: [&str; 3] = [
    "channel_notify.val_default",
    "channel_notify.val_on",
    "channel_notify.val_off",
];

fn preference_rows(props: ChannelNotifyProps) -> [(String, String); ChannelNotifyState::ROW_COUNT] {
    let keys: [(&str, &str); ChannelNotifyState::ROW_COUNT] = [
        (
            "channel_notify.row_mute",
            if props.mark_unread == ChannelMarkUnread::Mention {
                "channel_notify.val_on"
            } else {
                "channel_notify.val_off"
            },
        ),
        (
            "channel_notify.row_desktop",
            LEVEL_KEYS[props.desktop as usize],
        ),
        (
            "channel_notify.row_desktop_threads",
            THREAD_KEYS[props.desktop_threads as usize],
        ),
        ("channel_notify.row_push", LEVEL_KEYS[props.push as usize]),
        (
            "channel_notify.row_push_threads",
            THREAD_KEYS[props.push_threads as usize],
        ),
        (
            "channel_notify.row_ignore_mentions",
            IGNORE_KEYS[props.ignore_channel_mentions as usize],
        ),
        (
            "channel_notify.row_auto_follow",
            if props.channel_auto_follow_threads == ChannelAutoFollowThreads::On {
                "channel_notify.val_on"
            } else {
                "channel_notify.val_off"
            },
        ),
    ];
    keys.map(|(label, val)| (t!(label).into_owned(), t!(val).into_owned()))
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::ChannelNotifyProps;
    use kerm_tui::ThemePreset;
    use uuid::Uuid;

    use crate::{
        state::{AppState, ChannelNotifyState, Overlay},
        test_helpers::render_app_to_string,
    };

    fn render_modal(width: u16, height: u16, state: &AppState) -> String {
        render_app_to_string(state, width, height)
            .unwrap_or_else(|err| unreachable!("test terminal: {err}"))
    }

    fn sample_modal_state() -> AppState {
        let mut state = AppState::new(ThemePreset::Charm);
        state.open_overlay(Overlay::ChannelNotify(Box::new(ChannelNotifyState {
            channel_id: Uuid::from_u128(10),
            channel_label: "engineering-🚀-very-long-channel-name-for-truncation".to_owned(),
            props: ChannelNotifyProps::default(),
            selected: 1,
            saving: false,
            error: None,
            muted_by_category: Some("Projects".to_owned()),
        })));
        state
    }

    #[test]
    fn renders_channel_notify_modal_at_80x24_and_120x36() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let state = sample_modal_state();

        for (w, h) in [(80, 24), (120, 36)] {
            let rendered = render_modal(w, h, &state);
            for expected in [
                "Notifications",
                "Mute channel",
                "Desktop notifications",
                "Desktop thread replies",
                "Mobile push",
                "Mobile thread replies",
                "Ignore @channel",
                "Auto-follow threads",
                "Projects",
            ] {
                assert!(rendered.contains(expected), "missing {expected} at {w}x{h}");
            }
            let regions = state.layout.get();
            assert_eq!(regions.overlay_list.height, 7);
            assert!(regions.modal_cancel_btn.width > 0);
        }
    }

    #[test]
    #[expect(
        clippy::significant_drop_tightening,
        reason = "RAII locale guard must stay held through the French render assertions"
    )]
    fn renders_channel_notify_saving_error_and_french_states_at_80x24() {
        let mut locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = sample_modal_state();
        if let Overlay::ChannelNotify(modal) = &mut state.overlay {
            modal.saving = true;
        }
        assert!(render_modal(80, 24, &state).contains("Saving preferences"));

        if let Overlay::ChannelNotify(modal) = &mut state.overlay {
            modal.saving = false;
            modal.error = Some("HTTP 500 failed".to_owned());
        }
        assert!(render_modal(80, 24, &state).contains("HTTP 500 failed"));

        locale.switch("fr");
        let rendered = render_modal(80, 24, &state);
        assert!(rendered.contains("Mettre en sourdine"));
        assert!(rendered.contains("Notifications bureau"));
        assert!(rendered.contains("Notifications mobile"));
    }
}
