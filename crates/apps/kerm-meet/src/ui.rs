//! Pure Ratatui rendering for `kerm-meet` (Charm frameless aesthetic, zero hardcoded colors).

mod lobby;
mod room;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::state::{AppState, Screen};

const MIN_WIDTH: u16 = 60;
const MIN_HEIGHT: u16 = 16;

/// Renders the entire `kerm-meet` frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        draw_resize_notice(frame, area, state);
        return;
    }

    match state.screen {
        Screen::Lobby => lobby::draw(frame, area, state),
        Screen::Room => room::draw(frame, area, state),
    }
}

fn draw_resize_notice(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(area);
    let notice = Paragraph::new(t!("app.resize_notice").into_owned())
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(state.theme.text_muted));
    frame.render_widget(notice, mid);
}

#[cfg(test)]
mod tests {
    use kerm_meet_rt::{ConnectionState, MediaFlags, Participant, RoomMessage};
    use kerm_tui::ThemePreset;
    use ratatui::{Terminal, backend::TestBackend};

    use super::draw;
    use crate::state::{AppState, Screen};

    fn render_to_string(state: &AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
        let _ = terminal.draw(|f| draw(f, state));
        let buf = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_lobby_room_and_small_resize_notice() {
        let mut state = AppState::new(
            ThemePreset::Charm,
            "Alice".to_owned(),
            vec!["standup-dev".to_owned()],
        );
        let small = render_to_string(&state, 40, 10);
        assert!(small.contains("60×16"));

        let lobby = render_to_string(&state, 80, 24);
        assert!(lobby.contains("kerm-meet"));
        assert!(lobby.contains("standup-dev"));

        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.upsert_participant(Participant {
            endpoint_id: "me1234".to_owned(),
            nick: "Alice".to_owned(),
            media: MediaFlags::default(),
            role: Some("moderator".to_owned()),
            is_self: true,
        });
        state.messages.push(RoomMessage {
            sender_id: "me1234".to_owned(),
            sender_nick: "Alice".to_owned(),
            body: "Hello live room!".to_owned(),
            timestamp_ms: 0,
            is_self: true,
        });
        let room = render_to_string(&state, 80, 24);
        assert!(room.contains("standup-dev"));
        assert!(room.contains("Alice"));
        assert!(room.contains("Hello live room!"));
    }
}
