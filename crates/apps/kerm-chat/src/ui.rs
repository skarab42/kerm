//! Top-level open Charm-inspired Ratatui layout and rendering entry point.

mod delete_confirm;
mod footer;
mod media_preview;
mod message_item;
mod messages;
mod messages_header;
mod onboarding;
mod overlays;
pub(crate) mod reaction_picker;
mod sidebar;
mod status_picker;
#[cfg(test)]
mod tests;
mod theme_picker;
mod thread;
mod workspace_picker;

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;

pub(crate) use self::footer::{build_help_bar_line, render_modal_footer};
use crate::{
    command::{SlashCompletion, ghost_suffix},
    format::sanitize_terminal_text,
    state::{
        AppState, Banner, BannerKind, CompletionVisibility, FocusPane, LayoutRegions, Overlay,
        Screen,
    },
};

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
    footer::render_help_bar(frame, root[4], state);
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
    render_transient_overlays(frame, sections[1], sections[2], state);

    let composer_focused = state.focus == FocusPane::Composer;
    render_horizontal_divider(frame, sections[3], &state.theme, composer_focused);
    render_composer(frame, sections[4], state);
}

fn render_transient_overlays(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
) {
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        render_editing_line(frame, slot_area, &state.theme);
    } else if !state.pending_attachments.is_empty() {
        render_attachments_line(frame, slot_area, &state.pending_attachments, &state.theme);
    } else if let Some(typing) = state.typing_banner().map(|s| sanitize_terminal_text(&s)) {
        render_typing_line(frame, slot_area, &typing, &state.theme);
    }

    let completions = active_completions(state);
    let overlay_bottom = if completions.is_empty() {
        slot_area.y.saturating_add(slot_area.height)
    } else {
        let strip_area = Rect::new(slot_area.x, slot_area.y, slot_area.width, 1);
        frame.render_widget(Clear, strip_area);
        render_completion_strip(frame, strip_area, state, &completions);
        strip_area.y
    };

    if let Some(banner) = &state.banner {
        let toast = build_banner_toast(banner, &state.theme);
        let max_h = stream_area.height.saturating_add(slot_area.height).min(3);
        let toast_h = u16::try_from(toast.line_count(slot_area.width))
            .unwrap_or(2)
            .clamp(1, max_h);
        let top_y = overlay_bottom.saturating_sub(toast_h).max(stream_area.y);
        let toast_area = Rect::new(slot_area.x, top_y, slot_area.width, toast_h);
        frame.render_widget(Clear, toast_area);
        frame.render_widget(toast, toast_area);
    }
}

pub(super) fn render_editing_line(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let line = Line::from(vec![
        Span::styled(
            "  ✎ ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            t!("messages.editing_banner").into_owned(),
            Style::default().fg(theme.accent_secondary),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

pub(super) fn render_attachments_line(
    frame: &mut Frame<'_>,
    area: Rect,
    attachments: &[crate::attachments::PendingAttachment],
    theme: &Theme,
) {
    let total_size: u64 = attachments.iter().map(|a| a.size).sum();
    let size_label = crate::attachments::format_byte_size(total_size);
    let summary = if attachments.len() == 1 {
        let name = sanitize_terminal_text(&attachments[0].filename);
        t!(
            "attach.chip_single",
            name = name.as_str(),
            size = size_label.as_str()
        )
        .into_owned()
    } else {
        t!(
            "attach.chip_multi",
            count = attachments.len(),
            size = size_label.as_str()
        )
        .into_owned()
    };
    let hint = t!("attach.remove_hint").into_owned();
    let hint_w = Span::raw(&hint).width();
    let max_summary = usize::from(area.width).saturating_sub(hint_w + 8);
    let trimmed = sidebar::truncate_to_width(&summary, max_summary);
    let line = Line::from(vec![
        Span::styled(
            "  📎 ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trimmed, Style::default().fg(theme.accent_secondary)),
        Span::styled(format!("  {hint}"), Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_typing_line(frame: &mut Frame<'_>, area: Rect, typing: &str, theme: &Theme) {
    let line = Line::from(Span::styled(
        format!("  {typing}"),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn record_chat_regions(state: &AppState, messages: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.messages = messages;
    regions.composer = composer;
    state.layout.set(regions);
}

fn render_completion_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    completions: &[SlashCompletion],
) {
    let current = state.composer.lines().first().map_or("", String::as_str);
    let mut spans = vec![Span::styled(
        "  [Tab] ",
        Style::default()
            .fg(state.theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    )];

    for (idx, item) in completions.iter().take(8).enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let is_active = item.insert == current
            || (idx == 0 && !completions.iter().any(|c| c.insert == current));
        let style = if is_active {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        spans.push(Span::styled(sanitize_terminal_text(&item.label), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_banner_toast(banner: &Banner, theme: &Theme) -> Paragraph<'static> {
    let safe = sanitize_terminal_text(&banner.text);
    let dismiss = t!("error.dismiss_hint").into_owned();
    let (color, prefix) = match banner.kind {
        BannerKind::Error => (theme.error, "!"),
        BannerKind::Info => (theme.accent_secondary, "•"),
    };
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{prefix} {safe}  "), Style::default().fg(color)),
        Span::styled(dismiss, Style::default().fg(theme.text_muted)),
    ]);
    Paragraph::new(line).wrap(Wrap { trim: false })
}

fn active_completions(state: &AppState) -> Vec<SlashCompletion> {
    if state.focus == FocusPane::Composer
        && state.overlay == Overlay::None
        && state.editing_post.is_none()
        && state.completion_visibility == CompletionVisibility::Visible
    {
        state.slash_completions()
    } else {
        Vec::new()
    }
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::Composer && state.overlay == Overlay::None;
    let inner = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(2).max(1),
    );
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(inner);
    let prompt_color = if focused {
        state.theme.accent
    } else {
        state.theme.text_muted
    };
    let prompt = Line::from(Span::styled(
        "  ❯ ",
        Style::default()
            .fg(prompt_color)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(&state.composer, cols[1]);
    render_composer_ghost_text(frame, cols[1], state);
}

fn render_composer_ghost_text(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.composer.lines().len() != 1 {
        return;
    }
    let line = state.composer.lines()[0].as_str();
    let col = state.composer.cursor().1;
    if col < line.chars().count() {
        return;
    }
    let completions = active_completions(state);
    let Some(suffix) = ghost_suffix(line, &completions) else {
        return;
    };
    let offset = u16::try_from(Span::raw(line).width().saturating_add(1)).unwrap_or(u16::MAX);
    if offset >= area.width {
        return;
    }
    let ghost_area = Rect::new(
        area.x.saturating_add(offset),
        area.y,
        area.width.saturating_sub(offset),
        1,
    );
    let trimmed = sidebar::truncate_to_width(&suffix, usize::from(ghost_area.width));
    let span = Span::styled(
        trimmed,
        Style::default()
            .fg(state.theme.text_muted)
            .add_modifier(Modifier::DIM),
    );
    frame.render_widget(Paragraph::new(Line::from(span)), ghost_area);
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
