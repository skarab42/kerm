//! Keyboard and SGR mouse escape-sequence encoders for `tui-pilot`.

use clap::ValueEnum;

/// Mouse button identifiers for SGR mouse clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum MouseButton {
    /// Primary left mouse button.
    Left,
    /// Middle mouse button.
    Middle,
    /// Secondary right mouse button.
    Right,
}

/// Vertical scroll direction for SGR mouse wheel events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum ScrollDir {
    /// Wheel up.
    Up,
    /// Wheel down.
    Down,
}

/// Encode a human-readable key name (e.g. `Enter`, `Shift+Tab`, `Ctrl+k`, `Down`, `a`)
/// into terminal input bytes.
pub(crate) fn encode_key(spec: &str) -> Result<Vec<u8>, String> {
    let trimmed = spec.trim();
    if let Some(bytes) = encode_named_key(trimmed) {
        return Ok(bytes);
    }
    if let Some(bytes) = encode_modified_key(trimmed)? {
        return Ok(bytes);
    }
    if trimmed.chars().count() == 1 {
        return Ok(trimmed.as_bytes().to_vec());
    }
    Err(format!(
        "unsupported key specification `{spec}` (examples: Enter, Tab, Shift+Tab, Esc, Up, Down, Ctrl+k, Alt+x, a)"
    ))
}

/// Encode an SGR mouse press + release sequence at 0-indexed `(col, row)`.
pub(crate) fn encode_mouse_click(button: MouseButton, col: u16, row: u16) -> Vec<u8> {
    let code = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let mut seq = encode_sgr_event(code, col, row, 'M');
    seq.extend_from_slice(&encode_sgr_event(code, col, row, 'm'));
    seq
}

/// Encode an SGR mouse wheel event at 0-indexed `(col, row)`.
pub(crate) fn encode_mouse_scroll(dir: ScrollDir, col: u16, row: u16) -> Vec<u8> {
    let code = match dir {
        ScrollDir::Up => 64,
        ScrollDir::Down => 65,
    };
    encode_sgr_event(code, col, row, 'M')
}

fn encode_sgr_event(code: u8, col: u16, row: u16, suffix: char) -> Vec<u8> {
    let x = col.saturating_add(1);
    let y = row.saturating_add(1);
    format!("\x1b[<{code};{x};{y}{suffix}").into_bytes()
}

fn encode_named_key(spec: &str) -> Option<Vec<u8>> {
    let lower = spec.to_ascii_lowercase();
    let seq: &[u8] = match lower.as_str() {
        "enter" | "return" => b"\r",
        "tab" => b"\t",
        "shift+tab" | "backtab" => b"\x1b[Z",
        "esc" | "escape" => b"\x1b",
        "space" => b" ",
        "backspace" | "bs" => b"\x7f",
        "delete" | "del" => b"\x1b[3~",
        "insert" | "ins" => b"\x1b[2~",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "pageup" | "pgup" => b"\x1b[5~",
        "pagedown" | "pgdn" => b"\x1b[6~",
        _ => return encode_function_key(&lower),
    };
    Some(seq.to_vec())
}

fn encode_function_key(lower: &str) -> Option<Vec<u8>> {
    let seq: &[u8] = match lower {
        "f1" => b"\x1bOP",
        "f2" => b"\x1bOQ",
        "f3" => b"\x1bOR",
        "f4" => b"\x1bOS",
        "f5" => b"\x1b[15~",
        "f6" => b"\x1b[17~",
        "f7" => b"\x1b[18~",
        "f8" => b"\x1b[19~",
        "f9" => b"\x1b[20~",
        "f10" => b"\x1b[21~",
        "f11" => b"\x1b[23~",
        "f12" => b"\x1b[24~",
        _ => return None,
    };
    Some(seq.to_vec())
}

fn encode_modified_key(spec: &str) -> Result<Option<Vec<u8>>, String> {
    let Some((prefix, rest)) = spec.split_once('+') else {
        return Ok(None);
    };
    let modifier = prefix.to_ascii_lowercase();
    match modifier.as_str() {
        "ctrl" | "control" => encode_ctrl_key(rest).map(Some),
        "alt" | "meta" => encode_alt_key(rest).map(Some),
        "shift" => Ok(encode_shift_arrow(rest)),
        _ => Ok(None),
    }
}

fn encode_ctrl_key(key: &str) -> Result<Vec<u8>, String> {
    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "space" | "@" => return Ok(vec![0x00]),
        "[" => return Ok(vec![0x1b]),
        "\\" => return Ok(vec![0x1c]),
        "]" => return Ok(vec![0x1d]),
        "^" => return Ok(vec![0x1e]),
        "_" => return Ok(vec![0x1f]),
        "up" => return Ok(b"\x1b[1;5A".to_vec()),
        "down" => return Ok(b"\x1b[1;5B".to_vec()),
        "right" => return Ok(b"\x1b[1;5C".to_vec()),
        "left" => return Ok(b"\x1b[1;5D".to_vec()),
        _ => {}
    }
    let mut chars = lower.chars();
    let Some(ch) = chars.next() else {
        return Err("empty key after `Ctrl+`".to_owned());
    };
    if chars.next().is_some() || !ch.is_ascii_lowercase() {
        return Err(format!("unsupported Ctrl combination `Ctrl+{key}`"));
    }
    let byte = (ch as u8) - b'a' + 1;
    Ok(vec![byte])
}

fn encode_alt_key(key: &str) -> Result<Vec<u8>, String> {
    let mut out = vec![0x1b];
    if let Some(named) = encode_named_key(key) {
        out.extend_from_slice(&named);
        return Ok(out);
    }
    if key.chars().count() == 1 {
        out.extend_from_slice(key.as_bytes());
        return Ok(out);
    }
    Err(format!("unsupported Alt combination `Alt+{key}`"))
}

fn encode_shift_arrow(key: &str) -> Option<Vec<u8>> {
    let seq: &[u8] = match key.to_ascii_lowercase().as_str() {
        "up" => b"\x1b[1;2A",
        "down" => b"\x1b[1;2B",
        "right" => b"\x1b[1;2C",
        "left" => b"\x1b[1;2D",
        "enter" | "return" => b"\x1b[13;2u",
        _ => return None,
    };
    Some(seq.to_vec())
}
