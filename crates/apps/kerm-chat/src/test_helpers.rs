//! Shared test fixtures and `TestBackend` render helpers for `kerm-chat` unit tests.

use std::collections::BTreeMap;

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::{
    state::{AppState, LoadStatus},
    ui::draw,
};

pub(crate) fn test_post(id: Uuid, channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    Post {
        id,
        channel_id,
        user_id,
        root_id: None,
        original_id: None,
        message: message.to_owned(),
        kind: None,
        create_at: 1_700_000_000_000,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        metadata: None,
    }
}

pub(crate) fn ready_general_state() -> (AppState, Uuid) {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "general",
        "name": "general"
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"));
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    (state, ch_id)
}

pub(crate) fn render_app_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok((0..height)
        .map(|y| {
            (0..width)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Renders all scrolled pages of the `/help` modal at `(width, height)` into a single string.
pub(crate) fn render_full_help_modal(
    state: &mut AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    state.help_scroll = 0;
    let first = render_app_to_string(state, width, height)?;
    let max_scroll = state.layout.get().overlay_max_scroll;
    let mut pages = vec![first];
    let step = 12_u16;
    let mut offset = step;
    while offset < max_scroll {
        state.help_scroll = offset;
        pages.push(render_app_to_string(state, width, height)?);
        offset = offset.saturating_add(step);
    }
    if max_scroll > 0 {
        state.help_scroll = max_scroll;
        pages.push(render_app_to_string(state, width, height)?);
    }
    state.help_scroll = 0;
    Ok(pages.join("\n"))
}
