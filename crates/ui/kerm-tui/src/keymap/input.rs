//! Adapter converting [`termina::event::KeyEvent`] into canonical [`KeyInput`].

use kerm_app::keymap::{Key, KeyInput, KeyMods};
use termina::event::{KeyCode, KeyEvent, KeyEventKind, MediaKeyCode, Modifiers};

/// Converts a terminal [`KeyEvent`] into a canonical [`KeyInput`], returning `None` for
/// release events, modifier-only keys, and unsupported/unidentified key codes.
#[must_use]
pub fn key_event_to_input(key: KeyEvent) -> Option<KeyInput> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let mods = mods_from_termina(key.modifiers);
    if key.code == KeyCode::BackTab {
        return Some(KeyInput::new(Key::Tab, mods | KeyMods::SHIFT));
    }
    let logical = key_from_termina(key.code)?;
    Some(KeyInput::new(logical, mods))
}

fn mods_from_termina(from: Modifiers) -> KeyMods {
    let mut to = KeyMods::NONE;
    if from.contains(Modifiers::CONTROL) {
        to |= KeyMods::CTRL;
    }
    if from.intersects(Modifiers::ALT | Modifiers::META) {
        to |= KeyMods::ALT;
    }
    if from.contains(Modifiers::SUPER) {
        to |= KeyMods::SUPER;
    }
    if from.contains(Modifiers::SHIFT) {
        to |= KeyMods::SHIFT;
    }
    to
}

const fn key_from_termina(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::Backspace => Some(Key::Backspace),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Left => Some(Key::Left),
        KeyCode::Right => Some(Key::Right),
        KeyCode::Up => Some(Key::Up),
        KeyCode::Down => Some(Key::Down),
        KeyCode::Home => Some(Key::Home),
        KeyCode::End => Some(Key::End),
        KeyCode::PageUp => Some(Key::PageUp),
        KeyCode::PageDown => Some(Key::PageDown),
        KeyCode::Tab => Some(Key::Tab),
        KeyCode::Delete => Some(Key::Delete),
        KeyCode::Insert => Some(Key::Insert),
        KeyCode::Function(n) if n >= 1 && n <= 35 => Some(Key::Function(n)),
        KeyCode::Char(' ') => Some(Key::Space),
        KeyCode::Char(c) => Some(Key::Char(c)),
        KeyCode::Escape => Some(Key::Esc),
        KeyCode::ScrollLock => Some(Key::ScrollLock),
        KeyCode::NumLock => Some(Key::NumLock),
        KeyCode::PrintScreen => Some(Key::PrintScreen),
        KeyCode::Menu => Some(Key::Menu),
        KeyCode::Media(media) => media_key(media),
        KeyCode::Function(_)
        | KeyCode::Modifier(_)
        | KeyCode::Null
        | KeyCode::BackTab
        | KeyCode::KeypadBegin
        | KeyCode::CapsLock
        | KeyCode::Pause => None,
    }
}

const fn media_key(media: MediaKeyCode) -> Option<Key> {
    let key = match media {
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
        MediaKeyCode::Reverse | MediaKeyCode::FastForward | MediaKeyCode::Record => return None,
    };
    Some(key)
}

#[cfg(test)]
mod tests {
    use kerm_app::keymap::{
        CommonGlobalAction, CommonKeymap, CommonNavAction, DispatchOutcome, Key, KeyInput, KeyMods,
        KeymapPreset, TwoLayerAction,
    };
    use termina::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyEventState, MediaKeyCode, ModifierKeyCode, Modifiers,
    };

    use super::{
        super::{ChordEventExt, CommonKeymapEventExt},
        key_event_to_input,
    };

    #[test]
    fn maps_meta_function_media_space_and_backtab_events() {
        let cases = [
            (
                KeyEvent::new(KeyCode::Char('x'), Modifiers::META),
                Some(KeyInput::new(Key::Char('x'), KeyMods::ALT)),
            ),
            (
                KeyEvent::new(KeyCode::Char(' '), Modifiers::SHIFT),
                Some(KeyInput::new(Key::Space, KeyMods::SHIFT)),
            ),
            (
                KeyEvent::new(KeyCode::BackTab, Modifiers::NONE),
                Some(KeyInput::new(Key::Tab, KeyMods::SHIFT)),
            ),
            (
                KeyEvent::new(KeyCode::Function(1), Modifiers::NONE),
                Some(KeyInput::from(Key::Function(1))),
            ),
            (
                KeyEvent::new(KeyCode::Function(35), Modifiers::NONE),
                Some(KeyInput::from(Key::Function(35))),
            ),
            (
                KeyEvent::new(KeyCode::Media(MediaKeyCode::PlayPause), Modifiers::NONE),
                Some(KeyInput::from(Key::PlayPause)),
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(key_event_to_input(event), expected);
        }
    }

    #[test]
    fn ignores_unsupported_modifier_and_release_events() {
        let ignored = [
            KeyEvent::new(KeyCode::Function(0), Modifiers::NONE),
            KeyEvent::new(KeyCode::Function(36), Modifiers::NONE),
            KeyEvent::new(KeyCode::Media(MediaKeyCode::Record), Modifiers::NONE),
            KeyEvent::new(KeyCode::Null, Modifiers::NONE),
            KeyEvent::new(KeyCode::CapsLock, Modifiers::NONE),
            KeyEvent::new(KeyCode::Pause, Modifiers::NONE),
            KeyEvent::new(KeyCode::KeypadBegin, Modifiers::NONE),
            KeyEvent {
                code: KeyCode::Char('a'),
                modifiers: Modifiers::NONE,
                kind: KeyEventKind::Release,
                state: KeyEventState::NONE,
            },
            KeyEvent::new(
                KeyCode::Modifier(ModifierKeyCode::LeftControl),
                Modifiers::CONTROL,
            ),
        ];
        for event in ignored {
            assert_eq!(key_event_to_input(event), None);
        }
    }

    #[test]
    fn normalizes_shift_losslessly_across_modifiers_and_bare_keys() {
        let ctrl_shift = Modifiers::CONTROL | Modifiers::SHIFT;
        let alt_shift = Modifiers::ALT | Modifiers::SHIFT;

        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('C'), ctrl_shift)),
            Some(KeyInput::new(
                Key::Char('c'),
                KeyMods::CTRL | KeyMods::SHIFT
            ))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('1'), ctrl_shift)),
            Some(KeyInput::new(
                Key::Char('1'),
                KeyMods::CTRL | KeyMods::SHIFT
            ))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('7'), alt_shift)),
            Some(KeyInput::new(Key::Char('7'), KeyMods::ALT | KeyMods::SHIFT))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('K'), Modifiers::ALT)),
            Some(KeyInput::new(Key::Char('k'), KeyMods::ALT | KeyMods::SHIFT))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('g'), Modifiers::SHIFT)),
            Some(KeyInput::new(Key::Char('G'), KeyMods::NONE))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('{'), Modifiers::SHIFT)),
            Some(KeyInput::new(Key::Char('{'), KeyMods::NONE))
        );
        assert_eq!(
            key_event_to_input(KeyEvent::new(KeyCode::Char('?'), Modifiers::SHIFT)),
            Some(KeyInput::new(Key::Char('?'), KeyMods::NONE))
        );
    }

    #[test]
    fn chord_event_ext_ignores_release_and_routes_backtab_and_modal_nav() {
        let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        assert_eq!(
            vim.chord
                .dispatch_key(&vim.nav, KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE)),
            DispatchOutcome::Pending("g".to_owned())
        );
        let release = KeyEvent {
            code: KeyCode::Char('g'),
            modifiers: Modifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        };
        assert_eq!(
            vim.chord.dispatch_key(&vim.nav, release),
            DispatchOutcome::Unmatched
        );
        assert!(vim.chord.is_pending());
        assert_eq!(
            vim.chord
                .dispatch_key(&vim.nav, KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE)),
            DispatchOutcome::Matched(CommonNavAction::JumpTop)
        );

        assert_eq!(
            vim.chord.dispatch_key(
                &vim.global,
                KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT)
            ),
            DispatchOutcome::Matched(CommonGlobalAction::FocusPrev)
        );
        assert_eq!(
            vim.dispatch_modal_nav_key(KeyEvent::new(KeyCode::Char('j'), Modifiers::NONE)),
            DispatchOutcome::Matched(TwoLayerAction::Second(CommonNavAction::MoveDown))
        );
    }
}
