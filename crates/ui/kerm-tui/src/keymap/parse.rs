//! Parser for human-friendly keybinding sequence strings into canonical [`KeySeq`] values.

use super::keys::{Key, KeyInput, KeyMods, KeySeq, normalize_key_input};

/// Error returned when parsing a keybinding specification fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseKeyError {
    /// The key sequence string was empty or contained only whitespace.
    #[error("empty key sequence")]
    Empty,
    /// A modifier token was empty or unrecognized.
    #[error("unknown modifier `{0}`")]
    UnknownModifier(String),
    /// The key token was missing (for example, a trailing `+`).
    #[error("missing key in `{0}`")]
    MissingKey(String),
    /// The key token was not a recognized named key or single printable character.
    #[error("unknown key `{0}`")]
    UnknownKey(String),
}

/// Parses a human-friendly whitespace-separated key sequence into a normalized [`KeySeq`].
///
/// # Errors
///
/// Returns [`ParseKeyError`] if the input is empty or contains an invalid modifier or key name.
pub fn parse_key_seq(raw: &str) -> Result<KeySeq, ParseKeyError> {
    let mut inputs = Vec::new();
    for token in raw.split_whitespace() {
        inputs.push(parse_combo(token)?);
    }
    if inputs.is_empty() {
        return Err(ParseKeyError::Empty);
    }
    Ok(KeySeq(inputs))
}

fn parse_combo(combo: &str) -> Result<KeyInput, ParseKeyError> {
    let (mod_tokens, key_token) = split_combo(combo)?;
    let mut mods = KeyMods::NONE;
    for raw_mod in mod_tokens {
        mods |= parse_modifier(raw_mod)?;
    }
    let (key, extra_mods) = parse_key_token(key_token)?;
    Ok(normalize_key_input(key, mods | extra_mods))
}

fn split_combo(combo: &str) -> Result<(Vec<&str>, &str), ParseKeyError> {
    if combo == "+" {
        return Ok((Vec::new(), "+"));
    }
    if let Some(prefix) = combo.strip_suffix("++") {
        if prefix.is_empty() {
            return Err(ParseKeyError::UnknownModifier(String::new()));
        }
        let mods: Vec<&str> = prefix.split('+').collect();
        return Ok((mods, "+"));
    }
    let parts: Vec<&str> = combo.split('+').collect();
    let Some((&last, prefix)) = parts.split_last() else {
        return Err(ParseKeyError::MissingKey(combo.to_owned()));
    };
    if last.is_empty() {
        return Err(ParseKeyError::MissingKey(combo.to_owned()));
    }
    Ok((prefix.to_vec(), last))
}

fn parse_modifier(token: &str) -> Result<KeyMods, ParseKeyError> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Ok(KeyMods::CTRL),
        "alt" | "option" | "meta" => Ok(KeyMods::ALT),
        "shift" => Ok(KeyMods::SHIFT),
        "super" | "cmd" | "command" | "win" | "windows" => Ok(KeyMods::SUPER),
        _ => Err(ParseKeyError::UnknownModifier(token.to_owned())),
    }
}

fn parse_key_token(token: &str) -> Result<(Key, KeyMods), ParseKeyError> {
    let mut chars = token.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if !ch.is_control() && !ch.is_whitespace() {
            return Ok((Key::Char(ch), KeyMods::NONE));
        }
        return Err(ParseKeyError::UnknownKey(token.to_owned()));
    }
    if let Some(key) = parse_named_key(token) {
        return Ok(key);
    }
    if let Some(f_key) = parse_function_key(token) {
        return Ok((f_key, KeyMods::NONE));
    }
    Err(ParseKeyError::UnknownKey(token.to_owned()))
}

fn parse_named_key(token: &str) -> Option<(Key, KeyMods)> {
    let key = match token.to_ascii_lowercase().as_str() {
        "backtab" => return Some((Key::Tab, KeyMods::SHIFT)),
        "enter" | "return" | "cr" => Key::Enter,
        "esc" | "escape" => Key::Esc,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" | "bs" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "insert" | "ins" => Key::Insert,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "scrolllock" => Key::ScrollLock,
        "numlock" => Key::NumLock,
        "printscreen" => Key::PrintScreen,
        "menu" => Key::Menu,
        "play" => Key::Play,
        "pause" => Key::Pause,
        "playpause" => Key::PlayPause,
        "stop" => Key::Stop,
        "rewind" => Key::Rewind,
        "nexttrack" => Key::NextTrack,
        "prevtrack" => Key::PrevTrack,
        "volumedown" => Key::VolumeDown,
        "volumeup" => Key::VolumeUp,
        "mute" => Key::Mute,
        _ => return None,
    };
    Some((key, KeyMods::NONE))
}

fn parse_function_key(token: &str) -> Option<Key> {
    let rest = token.strip_prefix(['f', 'F'])?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u8 = rest.parse().ok()?;
    (1..=35).contains(&n).then_some(Key::Function(n))
}
