//! Room composer keyboard handling: slash completion, history recall, editing, and commands.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_meet_rt::MeetCommand;
use kerm_tui::{CompletionVisibility, ThemePreset, ghost_suffix, next_completion, prev_completion};
use rust_i18n::t;

use super::{Effect, video};
use crate::state::{AppState, Overlay};

pub(super) fn handle_room_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        handle_composer_esc(state);
        return Vec::new();
    }
    if key.code == KeyCode::Char('u') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.input_history.reset_navigation();
        state.clear_composer();
        return Vec::new();
    }
    let is_newline = (key.code == KeyCode::Enter
        && (key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT)))
        || (key.code == KeyCode::Char('j') && key.modifiers.contains(KeyModifiers::CONTROL));
    if is_newline {
        state.input_history.reset_navigation();
        state.composer.insert_newline();
        return Vec::new();
    }
    if key.code == KeyCode::Enter {
        return submit_chat_input(state);
    }
    if key.code == KeyCode::Right
        && key.modifiers == KeyModifiers::NONE
        && try_accept_ghost_completion(state)
    {
        return Vec::new();
    }
    if try_navigate_history(state, key) {
        return Vec::new();
    }
    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    kerm_tui::apply_composer_key(&mut state.composer, key);
    Vec::new()
}

pub(super) fn try_autocomplete_slash(state: &mut AppState, direction: isize) -> bool {
    let completions = state.slash_completions();
    let current = state.composer_text();
    let replacement = if direction >= 0 {
        next_completion(&current, &completions)
    } else {
        prev_completion(&current, &completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };
    let owned = replacement.to_owned();
    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn handle_composer_esc(state: &mut AppState) {
    if state.completion_visibility == CompletionVisibility::Visible
        && !state.slash_completions().is_empty()
    {
        state.completion_visibility = CompletionVisibility::Dismissed;
        return;
    }
    if state.banner.take().is_none() {
        state.input_history.reset_navigation();
        state.clear_composer();
    }
}

fn try_accept_ghost_completion(state: &mut AppState) -> bool {
    if state.completion_visibility != CompletionVisibility::Visible
        || state.composer.lines().len() != 1
    {
        return false;
    }
    let line = state.composer.lines()[0].as_str();
    let col = state.composer.cursor().1;
    if col < line.chars().count() {
        return false;
    }
    let completions = state.slash_completions();
    if ghost_suffix(line, &completions).is_none() {
        return false;
    }
    let Some(first) = completions.first() else {
        return false;
    };
    let owned = first.insert.clone();
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_navigate_history(state: &mut AppState, key: KeyEvent) -> bool {
    if key.modifiers != KeyModifiers::NONE {
        return false;
    }
    let row = state.composer.cursor().0;
    match key.code {
        KeyCode::Up if row == 0 => {
            let current = state.composer_text();
            if let Some(entry) = state.input_history.older(&current) {
                state.replace_composer_text_at_start(&entry);
                return true;
            }
            false
        }
        KeyCode::Down
            if state.input_history.is_browsing()
                && row.saturating_add(1) >= state.composer.lines().len() =>
        {
            if let Some(entry) = state.input_history.newer() {
                state.replace_composer_text(&entry);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn submit_chat_input(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer_text();
    let text = raw.trim().to_owned();
    state.clear_composer();
    if text.is_empty() {
        return Vec::new();
    }
    state.input_history.push(text.clone());
    if let Some(escaped) = text.strip_prefix("//") {
        let body = format!("/{escaped}");
        state.chat_scroll_offset = 0;
        state.unread_below = 0;
        return vec![Effect::SendMeetCommand(MeetCommand::SendChat(body))];
    }
    if let Some(cmd) = text.strip_prefix('/') {
        return handle_slash_command(state, cmd);
    }
    state.chat_scroll_offset = 0;
    state.unread_below = 0;
    vec![Effect::SendMeetCommand(MeetCommand::SendChat(text))]
}

fn handle_slash_command(state: &mut AppState, raw: &str) -> Vec<Effect> {
    let mut parts = raw.split_whitespace();
    let Some(name) = parts.next() else {
        return Vec::new();
    };
    match name {
        "quit" | "q" => {
            state.should_quit = true;
            vec![Effect::DisconnectSession]
        }
        "leave" => {
            state.reset_room();
            vec![Effect::DisconnectSession]
        }
        "help" | "?" => {
            state.overlay = Overlay::Help { scroll: 0 };
            Vec::new()
        }
        "audio" => vec![Effect::LoadAudioDevices {
            generation: state.session_generation,
        }],
        "camera" => vec![Effect::LoadCameraDevices {
            generation: state.session_generation,
        }],
        "cam" => handle_cam_command(state, parts.next()),
        "video" => handle_video_command(state, parts.next()),
        "theme" => handle_theme_command(state, parts.next()),
        _ => {
            state.banner = Some(t!("error.unknown_command").into_owned());
            Vec::new()
        }
    }
}

fn handle_cam_command(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let muted = match arg.map(str::to_ascii_lowercase).as_deref() {
        None => !state.local_media.video_muted,
        Some("on" | "1" | "true") => false,
        Some("off" | "0" | "false") => true,
        Some(_) => {
            state.banner = Some(t!("error.unknown_command").into_owned());
            return Vec::new();
        }
    };
    video::set_local_camera_muted(state, muted)
}

fn handle_video_command(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let next = match arg.map(str::to_ascii_lowercase).as_deref() {
        None => !state.video_enabled,
        Some("on" | "1" | "true") => true,
        Some("off" | "0" | "false") => false,
        Some(_) => {
            state.banner = Some(t!("error.unknown_command").into_owned());
            return Vec::new();
        }
    };
    video::set_video_enabled(state, next)
}

fn handle_theme_command(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let Some(name) = arg else {
        state.open_theme_picker();
        return Vec::new();
    };
    if let Some(preset) = ThemePreset::parse_name(name) {
        state.set_theme(preset);
        state.banner = None;
        vec![Effect::SaveTheme(preset)]
    } else {
        state.banner = Some(
            t!(
                "error.unknown_theme",
                themes = ThemePreset::available_names()
            )
            .into_owned(),
        );
        Vec::new()
    }
}
