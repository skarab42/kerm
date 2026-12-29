//! Native lossless key model, modifier bitflags, and canonical normalization.

use std::{
    fmt,
    ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign},
    str::FromStr,
};

pub use super::parse::{ParseKeyError, parse_key_seq};

/// Bitflags representing keyboard modifiers (`Ctrl`, `Alt`, `Shift`, `Super`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct KeyMods(u8);

impl KeyMods {
    /// No modifier keys pressed.
    pub const NONE: Self = Self(0);
    /// Control modifier (`Ctrl` / `Control`).
    pub const CTRL: Self = Self(1 << 0);
    /// Alt / Option / Meta modifier.
    pub const ALT: Self = Self(1 << 1);
    /// Shift modifier.
    pub const SHIFT: Self = Self(1 << 2);
    /// Super / Command / Windows modifier.
    pub const SUPER: Self = Self(1 << 3);

    /// Returns `true` when no modifier bits are set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when all bits in `other` are set in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when any bit in `other` is set in `self`.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Returns the bitwise union of `self` and `other`.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `self` with all bits from `other` cleared.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for KeyMods {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl BitOrAssign for KeyMods {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for KeyMods {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for KeyMods {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

/// Logical key identity without modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    /// Single non-control, non-whitespace Unicode character.
    Char(char),
    /// Space bar (distinct from [`Self::Char`] so `Shift+Space` and `Ctrl+Space` stay lossless).
    Space,
    /// Enter / Return key.
    Enter,
    /// Escape key.
    Esc,
    /// Tab key (`BackTab` normalizes to `Tab` with [`KeyMods::SHIFT`]).
    Tab,
    /// Backspace key.
    Backspace,
    /// Delete key.
    Delete,
    /// Insert key.
    Insert,
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Function key `F1`..=`F35`.
    Function(u8),
    /// Scroll Lock key.
    ScrollLock,
    /// Num Lock key.
    NumLock,
    /// Print Screen key.
    PrintScreen,
    /// Menu / Context key.
    Menu,
    /// Media Play key.
    Play,
    /// Media Pause key.
    Pause,
    /// Media Play/Pause toggle key.
    PlayPause,
    /// Media Stop key.
    Stop,
    /// Media Rewind key.
    Rewind,
    /// Media Next Track key.
    NextTrack,
    /// Media Previous Track key.
    PrevTrack,
    /// Media Volume Down key.
    VolumeDown,
    /// Media Volume Up key.
    VolumeUp,
    /// Media Mute key.
    Mute,
}

impl Key {
    /// Returns the canonical TOML name for named keys, or `None` for [`Self::Char`] and [`Self::Function`].
    #[must_use]
    pub const fn canonical_name(self) -> Option<&'static str> {
        match self {
            Self::Space => Some("Space"),
            Self::Enter => Some("Enter"),
            Self::Esc => Some("Esc"),
            Self::Tab => Some("Tab"),
            Self::Backspace => Some("Backspace"),
            Self::Delete => Some("Delete"),
            Self::Insert => Some("Insert"),
            Self::Up => Some("Up"),
            Self::Down => Some("Down"),
            Self::Left => Some("Left"),
            Self::Right => Some("Right"),
            Self::Home => Some("Home"),
            Self::End => Some("End"),
            Self::PageUp => Some("PageUp"),
            Self::PageDown => Some("PageDown"),
            Self::ScrollLock => Some("ScrollLock"),
            Self::NumLock => Some("NumLock"),
            Self::PrintScreen => Some("PrintScreen"),
            Self::Menu => Some("Menu"),
            Self::Play => Some("Play"),
            Self::Pause => Some("Pause"),
            Self::PlayPause => Some("PlayPause"),
            Self::Stop => Some("Stop"),
            Self::Rewind => Some("Rewind"),
            Self::NextTrack => Some("NextTrack"),
            Self::PrevTrack => Some("PrevTrack"),
            Self::VolumeDown => Some("VolumeDown"),
            Self::VolumeUp => Some("VolumeUp"),
            Self::Mute => Some("Mute"),
            Self::Char(_) | Self::Function(_) => None,
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Char(ch) => write!(f, "{ch}"),
            Self::Function(n) => write!(f, "F{n}"),
            other => f.write_str(other.canonical_name().unwrap_or("")),
        }
    }
}

/// Canonical single key chord step consisting of a [`Key`] and its [`KeyMods`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyInput {
    /// Logical key identity.
    pub key: Key,
    /// Canonical modifier flags.
    pub mods: KeyMods,
}

impl KeyInput {
    /// Creates a canonically normalized [`KeyInput`].
    #[must_use]
    pub fn new(key: Key, mods: KeyMods) -> Self {
        normalize_key_input(key, mods)
    }
}

impl From<Key> for KeyInput {
    fn from(key: Key) -> Self {
        Self::new(key, KeyMods::NONE)
    }
}

/// Non-empty sequence of [`KeyInput`] steps (single key or multi-key chord).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeySeq(pub(super) Vec<KeyInput>);

impl KeySeq {
    /// Returns the underlying slice of [`KeyInput`] steps.
    #[must_use]
    pub fn as_slice(&self) -> &[KeyInput] {
        &self.0
    }

    /// Returns the number of key steps in the sequence.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns `true` if the sequence has no steps (always `false` for parsed sequences).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl AsRef<[KeyInput]> for KeySeq {
    fn as_ref(&self) -> &[KeyInput] {
        self.as_slice()
    }
}

impl FromStr for KeySeq {
    type Err = ParseKeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_key_seq(s)
    }
}

/// Applies canonical lossless `Shift` and `Space` normalization to `(key, mods)`.
pub(super) fn normalize_key_input(key: Key, mods: KeyMods) -> KeyInput {
    let key = if key == Key::Char(' ') {
        Key::Space
    } else {
        key
    };
    let Key::Char(ch) = key else {
        return KeyInput { key, mods };
    };
    if mods.contains(KeyMods::CTRL) {
        let canonical = if ch.is_ascii_alphabetic() {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        return KeyInput {
            key: Key::Char(canonical),
            mods,
        };
    }
    if mods.intersects(KeyMods::ALT | KeyMods::SUPER) {
        if ch.is_ascii_alphabetic() {
            let next_mods = if ch.is_ascii_uppercase() {
                mods | KeyMods::SHIFT
            } else {
                mods
            };
            return KeyInput {
                key: Key::Char(ch.to_ascii_lowercase()),
                mods: next_mods,
            };
        }
        return KeyInput { key, mods };
    }
    if mods == KeyMods::SHIFT {
        if ch.is_ascii_alphabetic() {
            return KeyInput {
                key: Key::Char(ch.to_ascii_uppercase()),
                mods: KeyMods::NONE,
            };
        }
        if !ch.is_alphanumeric() {
            return KeyInput {
                key: Key::Char(ch),
                mods: KeyMods::NONE,
            };
        }
    }
    KeyInput { key, mods }
}
