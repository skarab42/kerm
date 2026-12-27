//! Centered `/ws` workspace modal picker.

use kerm_chat_api::models::server::Server;
use kerm_tui::{Theme, list_window, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, WorkspacePickerState},
    ui::help_bar::{ModalNavMode, render_nav_confirm_cancel_footer},
};

/// Renders the `/ws` workspace picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: WorkspacePickerState,
) {
    let rows = state.servers.len().clamp(1, 10);
    let modal_height = u16::try_from(rows.saturating_add(6)).unwrap_or(10);
    let title = t!("workspace_picker.title");
    let modal = render_modal_frame(frame, area, (56, modal_height), &title, &state.theme);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),    // workspace list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);

    let (start, end) = list_window(
        picker.selected,
        state.servers.len(),
        usize::from(chunks[0].height),
    );

    let mut regions = state.layout.get();
    regions.overlay_list = chunks[0];
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let lines = build_workspace_lines(state, picker, start..end, usize::from(chunks[0].width));
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    render_nav_confirm_cancel_footer(
        frame,
        chunks[2],
        state,
        ModalNavMode::Picker,
        (&t!("help.nav"), &t!("help.open"), &t!("switcher.cancel")),
    );
}

fn build_workspace_lines(
    state: &AppState,
    picker: WorkspacePickerState,
    window: std::ops::Range<usize>,
    width: usize,
) -> Vec<Line<'static>> {
    state
        .servers
        .iter()
        .enumerate()
        .skip(window.start)
        .take(window.len())
        .map(|(idx, server)| {
            workspace_row_line(
                server,
                idx == picker.selected,
                idx == state.active_server_idx,
                width,
                &state.theme,
            )
        })
        .collect()
}

fn workspace_row_line(
    server: &Server,
    selected: bool,
    is_current: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let current_suffix = if is_current {
        format!("  ({})", t!("theme_picker.current"))
    } else {
        String::new()
    };
    let sub_suffix = format!("  {}", sanitize_terminal_text(server.name.as_str()));
    let badge_span = server_badge_span(server, theme);
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let reserved =
        2 + Span::raw(&sub_suffix).width() + Span::raw(&current_suffix).width() + badge_w;
    let display = truncate_to_width(
        &sanitize_terminal_text(&server.display_name),
        width.saturating_sub(reserved),
    );

    let mut spans = vec![
        Span::styled(format!("{marker}{display}"), name_style),
        Span::styled(sub_suffix, Style::default().fg(theme.text_muted)),
    ];
    if let Some(badge) = badge_span {
        spans.push(badge);
    }
    if !current_suffix.is_empty() {
        spans.push(Span::styled(
            current_suffix,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    Line::from(spans)
}

fn server_badge_span(server: &Server, theme: &Theme) -> Option<Span<'static>> {
    let badges = server.badges?;
    if let Some(mentions) = badges.mentions.filter(|&n| n > 0) {
        return Some(Span::styled(
            format!("  @{mentions}"),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let unread = badges
        .unreads
        .filter(|&n| n > 0)
        .or_else(|| badges.total.filter(|&n| n > 0))?;
    Some(Span::styled(
        format!("  ● {unread}"),
        Style::default().fg(theme.accent_secondary),
    ))
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::{
        Subdomain,
        models::server::{Server, ServerBadges},
    };
    use kerm_tui::Theme;
    use uuid::Uuid;

    use super::workspace_row_line;

    fn sample_server(badges: Option<ServerBadges>) -> Result<Server, Box<dyn std::error::Error>> {
        Ok(Server {
            id: Uuid::from_u128(1),
            name: Subdomain::parse("acme")?,
            display_name: "Acme Corp".to_owned(),
            description: None,
            product_id: None,
            account_id: None,
            pack_name: None,
            user_id: None,
            role: None,
            status: None,
            badges,
            user: None,
            team_id: None,
        })
    }

    #[test]
    fn workspace_row_renders_mention_and_unread_badges() -> Result<(), Box<dyn std::error::Error>> {
        let theme = Theme::monochrome();
        let mention_srv = sample_server(Some(ServerBadges {
            mentions: Some(3),
            unreads: Some(9),
            total: Some(12),
        }))?;
        let mention_line: String = workspace_row_line(&mention_srv, false, false, 60, &theme)
            .spans
            .into_iter()
            .map(|s| s.content.into_owned())
            .collect();
        assert!(mention_line.contains("@3"), "line was: {mention_line}");

        let unread_srv = sample_server(Some(ServerBadges {
            mentions: Some(0),
            unreads: Some(5),
            total: Some(5),
        }))?;
        let unread_line: String = workspace_row_line(&unread_srv, false, false, 60, &theme)
            .spans
            .into_iter()
            .map(|s| s.content.into_owned())
            .collect();
        assert!(unread_line.contains("● 5"), "line was: {unread_line}");
        Ok(())
    }
}
