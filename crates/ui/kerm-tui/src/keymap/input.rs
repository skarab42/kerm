//! Adapter converting [`termina::event::KeyEvent`] into [`keybinds::KeyInput`].

use keybinds::{Key, KeyInput, Mods};
use termina::event::{KeyCode, KeyEvent, KeyEventKind, MediaKeyCode, Modifiers};

pub(super) fn key_event_to_input(mut key: KeyEvent) -> KeyInput {
    if key.kind == KeyEventKind::Release {
        return KeyInput::from(Key::Ignored);
    }
    if key.code == KeyCode::BackTab {
        return KeyInput::new(Key::Tab, mods_from_termina(key.modifiers) | Mods::SHIFT);
    }
    if key.modifiers.contains(Modifiers::SHIFT)
        && let KeyCode::Char(ch) = key.code
        && ch.is_ascii_lowercase()
    {
        key.code = KeyCode::Char(ch.to_ascii_uppercase());
    }
    KeyInput::new(key_from_termina(key.code), mods_from_termina(key.modifiers))
}

fn mods_from_termina(from: Modifiers) -> Mods {
    let mut to = Mods::NONE;
    if from.contains(Modifiers::CONTROL) {
        to |= Mods::CTRL;
    }
    if from.intersects(Modifiers::ALT | Modifiers::META) {
        to |= Mods::ALT;
    }
    if from.contains(Modifiers::SUPER) {
        to |= Mods::SUPER;
    }
    if from.contains(Modifiers::SHIFT) {
        to |= Mods::SHIFT;
    }
    to
}

const fn key_from_termina(code: KeyCode) -> Key {
    match code {
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Enter => Key::Enter,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Tab => Key::Tab,
        KeyCode::Delete => Key::Delete,
        KeyCode::Insert => Key::Insert,
        KeyCode::Function(n) => function_key(n),
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Escape => Key::Esc,
        KeyCode::ScrollLock => Key::ScrollLock,
        KeyCode::NumLock => Key::NumLock,
        KeyCode::PrintScreen => Key::PrintScreen,
        KeyCode::Menu => Key::Menu,
        KeyCode::Media(media) => media_key(media),
        KeyCode::Modifier(_) | KeyCode::Null => Key::Ignored,
        KeyCode::BackTab | KeyCode::KeypadBegin | KeyCode::CapsLock | KeyCode::Pause => {
            Key::Unidentified
        }
    }
}

const fn function_key(n: u8) -> Key {
    match n {
        1 => Key::F1,
        2 => Key::F2,
        3 => Key::F3,
        4 => Key::F4,
        5 => Key::F5,
        6 => Key::F6,
        7 => Key::F7,
        8 => Key::F8,
        9 => Key::F9,
        10 => Key::F10,
        11 => Key::F11,
        12 => Key::F12,
        13 => Key::F13,
        14 => Key::F14,
        15 => Key::F15,
        16 => Key::F16,
        17 => Key::F17,
        18 => Key::F18,
        19 => Key::F19,
        20 => Key::F20,
        21 => Key::F21,
        22 => Key::F22,
        23 => Key::F23,
        24 => Key::F24,
        25 => Key::F25,
        26 => Key::F26,
        27 => Key::F27,
        28 => Key::F28,
        29 => Key::F29,
        30 => Key::F30,
        31 => Key::F31,
        32 => Key::F32,
        33 => Key::F33,
        34 => Key::F34,
        35 => Key::F35,
        _ => Key::Unidentified,
    }
}

const fn media_key(media: MediaKeyCode) -> Key {
    match media {
        MediaKeyCode::Play => Key::Play,
        MediaKeyCode::Pause => Key::Pause,
        MediaKeyCode::PlayPause => Key::PlayPause,
        MediaKeyCode::Stop => Key::Stop,
        MediaKeyCode::Rewind => Key::Rewind,
        MediaKeyCode::TrackNext => Key::NextTrack,
        MediaKeyCode::TrackPrevious => Key::PrevTrack,
        MediaKeyCode::LowerVolume => Key::VolumeDown,
        MediaKeyCode::RaiseVolume => Key::VolumeUp,
        MediaKeyCode::MuteVolume => Key::Mute,
        MediaKeyCode::Reverse | MediaKeyCode::FastForward | MediaKeyCode::Record => {
            Key::Unidentified
        }
    }
}

#[cfg(test)]
mod tests {
    use keybinds::{Key, KeyInput, Mods};
    use termina::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyEventState, MediaKeyCode, ModifierKeyCode, Modifiers,
    };

    use super::key_event_to_input;

    #[test]
    fn maps_meta_function_media_modifier_null_and_release_events() {
        let cases = [
            (
                KeyEvent::new(KeyCode::Char('x'), Modifiers::META),
                KeyInput::new(Key::Char('x'), Mods::ALT),
            ),
            (
                KeyEvent::new(KeyCode::Function(1), Modifiers::NONE),
                KeyInput::from(Key::F1),
            ),
            (
                KeyEvent::new(KeyCode::Function(35), Modifiers::NONE),
                KeyInput::from(Key::F35),
            ),
            (
                KeyEvent::new(KeyCode::Function(0), Modifiers::NONE),
                KeyInput::from(Key::Unidentified),
            ),
            (
                KeyEvent::new(KeyCode::Media(MediaKeyCode::PlayPause), Modifiers::NONE),
                KeyInput::from(Key::PlayPause),
            ),
            (
                KeyEvent::new(KeyCode::Media(MediaKeyCode::Record), Modifiers::NONE),
                KeyInput::from(Key::Unidentified),
            ),
            (
                KeyEvent::new(KeyCode::Null, Modifiers::NONE),
                KeyInput::from(Key::Ignored),
            ),
            (
                KeyEvent {
                    code: KeyCode::Char('a'),
                    modifiers: Modifiers::NONE,
                    kind: KeyEventKind::Release,
                    state: KeyEventState::NONE,
                },
                KeyInput::from(Key::Ignored),
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(key_event_to_input(event), expected);
        }
        assert_eq!(
            key_event_to_input(KeyEvent::new(
                KeyCode::Modifier(ModifierKeyCode::LeftControl),
                Modifiers::CONTROL
            ))
            .key(),
            Key::Ignored
        );
    }
}
