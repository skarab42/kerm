//! Top-level Ratatui rendering for `kerm-meet`.

mod device_pickers;
mod help;
mod lobby;
mod overlays;
mod room;
mod room_footer;
mod room_header;
mod room_sidebar;
mod room_video;

use kerm_tui::{MIN_TERMINAL_HEIGHT, MIN_TERMINAL_WIDTH, render_too_small};
use ratatui::Frame;
use rust_i18n::t;

use crate::state::{AppState, LayoutRegions, Screen};

/// Renders the entire `kerm-meet` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    state.layout.set(LayoutRegions::default());
    let area = frame.area();
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        let title = t!("app.too_small_title").into_owned();
        let hint = t!(
            "app.too_small_hint",
            min_w = MIN_TERMINAL_WIDTH,
            min_h = MIN_TERMINAL_HEIGHT,
            width = area.width,
            height = area.height,
        )
        .into_owned();
        render_too_small(frame, area, &title, &hint, &state.theme);
        return;
    }

    match state.screen {
        Screen::Lobby => lobby::render(frame, area, state),
        Screen::Room => room::render(frame, area, state),
    }

    overlays::render(frame, area, state);
}

#[cfg(test)]
mod tests;
