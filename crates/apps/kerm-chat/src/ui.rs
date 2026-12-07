//! Top-level open Charm-inspired Ratatui layout and rendering entry point.

mod composer;
mod delete_confirm;
mod footer;
mod help_bar;
mod media_preview;
mod message_attachments;
mod message_item;
mod messages;
mod messages_header;
mod onboarding;
mod overlays;
pub(crate) mod reaction_picker;
mod sidebar;
mod sidebar_rows;
mod status_picker;
#[cfg(test)]
mod tests;
mod theme_picker;
mod thread;
mod thread_chrome;
mod workspace_picker;

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

pub(crate) use self::help_bar::{build_help_bar_line, render_modal_footer};
use crate::state::{AppState, FocusPane, LayoutRegions, Screen};

/// Minimum terminal width supported by the chat layout before showing the resize notice.
pub(crate) const MIN_TERMINAL_WIDTH: u16 = 60;

/// Minimum terminal height supported by the chat layout before showing the resize notice.
pub(crate) const MIN_TERMINAL_HEIGHT: u16 = 16;

/// Braille spinner frames used for lightweight loading indicators.
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Renders the entire `kerm-chat` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    state.layout.set(LayoutRegions::default());
    let area = frame.area();
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        render_too_small(frame, area, &state.theme);
        return;
    }

    if let Screen::Onboarding(onboarding_state) = &state.screen {
        onboarding::render(frame, area, onboarding_state, &state.theme);
        return;
    }

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(10),
            Constraint::Length(1), // thin divider above footer
            Constraint::Length(1), // status strip
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // Charm help bar
        ])
        .split(area);

    let sidebar_width = if area.width < 70 {
        (area.width / 3).clamp(16, 28)
    } else {
        28
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(sidebar_width),
            Constraint::Length(1),
            Constraint::Min(24),
        ])
        .split(root[0]);

    let mut regions = state.layout.get();
    regions.sidebar = columns[0];
    state.layout.set(regions);

    sidebar::render(frame, columns[0], state);
    render_vertical_divider(frame, columns[1], &state.theme);
    render_main_workspace(frame, columns[2], area.width, state);
    render_horizontal_divider(frame, root[1], &state.theme, false);
    footer::render_status_strip(frame, root[2], state);
    help_bar::render_help_bar(frame, root[4], state);
    overlays::render(frame, area, state);
}

fn render_too_small(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let title = t!("app.too_small_title").into_owned();
    let hint = t!(
        "app.too_small_hint",
        min_w = MIN_TERMINAL_WIDTH,
        min_h = MIN_TERMINAL_HEIGHT,
        width = area.width,
        height = area.height,
    )
    .into_owned();

    let lines = vec![
        Line::from(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(hint, Style::default().fg(theme.text_muted))),
    ];
    let top_pad = area.height.saturating_sub(2) / 2;
    let box_area = Rect::new(
        area.x,
        area.y.saturating_add(top_pad),
        area.width,
        area.height.saturating_sub(top_pad),
    );
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        box_area,
    );
}

fn render_main_workspace(frame: &mut Frame<'_>, area: Rect, total_width: u16, state: &AppState) {
    let narrow_thread = state.thread.is_some() && total_width < thread::THREAD_SPLIT_MIN_WIDTH;
    let mut regions = state.layout.get();
    regions.narrow_thread_only = narrow_thread;
    state.layout.set(regions);

    if state.thread.is_none() {
        render_chat_column(frame, area, state);
        return;
    }
    if narrow_thread {
        thread::render(frame, area, state, true);
        return;
    }
    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(60),
            Constraint::Length(1),
            Constraint::Percentage(40),
        ])
        .split(area);

    render_chat_column(frame, split[0], state);
    render_vertical_divider(frame, split[1], &state.theme);
    thread::render(frame, split[2], state, false);
}

fn render_chat_column(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let composer_lines = u16::try_from(state.composer.lines().len().clamp(1, 4)).unwrap_or(1);
    let composer_height = composer_lines.saturating_add(2);

    // Fixed-height transient slot (sections[2]) prevents message stream jumping when
    // typing indicators, toasts, or slash completions appear and disappear.
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),               // channel header + thin rule
            Constraint::Min(6),                  // author-grouped message stream
            Constraint::Length(1),               // fixed transient slot (typing)
            Constraint::Length(1),               // thin rule above composer
            Constraint::Length(composer_height), // open Charm composer
        ])
        .split(area);

    record_chat_regions(state, sections[0].union(sections[1]), sections[4]);
    messages_header::render_header(frame, sections[0], state);
    messages::render_stream(frame, sections[1], state);
    composer::render_transient_overlays(frame, sections[1], sections[2], state);

    let composer_focused = state.focus == FocusPane::Composer;
    render_horizontal_divider(frame, sections[3], &state.theme, composer_focused);
    composer::render_composer(frame, sections[4], state);
}

fn record_chat_regions(state: &AppState, messages: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.messages = messages;
    regions.composer = composer;
    state.layout.set(regions);
}

fn render_vertical_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let style = Style::default().fg(theme.divider);
    let lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| Line::from(Span::styled("│", style)))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_horizontal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    let (ch, color) = if focused {
        ("━", theme.accent)
    } else {
        ("─", theme.divider)
    };
    let rule = ch.repeat(usize::from(area.width));
    let line = Line::from(Span::styled(rule, Style::default().fg(color)));
    frame.render_widget(Paragraph::new(line), area);
}

/// Returns the Braille spinner glyph for `frame_idx`.
pub(crate) const fn spinner_glyph(frame_idx: usize) -> &'static str {
    SPINNER_FRAMES[frame_idx % SPINNER_FRAMES.len()]
}

/// Returns the status dot glyph and theme color for a user's [`PresenceState`].
pub(crate) const fn presence_dot(
    status: Option<&kerm_chat_api::models::user::PresenceState>,
    theme: &Theme,
) -> (&'static str, Color) {
    use kerm_chat_api::models::user::PresenceState;
    match status {
        Some(PresenceState::Online) => ("●", theme.status_online),
        Some(PresenceState::Away) => ("◐", theme.status_away),
        Some(PresenceState::Dnd) => ("●", theme.status_dnd),
        Some(PresenceState::Offline | PresenceState::Other(_)) | None => {
            ("○", theme.status_offline)
        }
    }
}
