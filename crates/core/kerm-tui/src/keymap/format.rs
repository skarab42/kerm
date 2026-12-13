//! Compact human-readable keycap formatting for status bars, help modals, and pending chords.

use keybinds::{Key, KeyInput, KeySeq, Mods};

/// Formats a single [`KeyInput`] as a compact terminal keycap label (e.g. `↵`, `Shift+↵`, `Ctrl+K`, `Ctrl+Shift+C`, `↑`).
#[must_use]
pub fn format_key_input(input: &KeyInput) -> String {
    let mut mods = input.mods();
    if mods.contains(Mods::CTRL)
        && let Key::Char(ch) = input.key()
        && ch.is_ascii_uppercase()
    {
        mods |= Mods::SHIFT;
    }
    let mut out = String::new();
    format_mods(mods, &mut out);
    if !out.is_empty() {
        out.push('+');
    }
    format_key(input.key(), input.mods(), &mut out);
    out
}

/// Formats a slice of [`KeyInput`]s as a space-separated key sequence (e.g. `g g`, `Ctrl+X Ctrl+S`).
#[must_use]
pub fn format_key_inputs(inputs: &[KeyInput]) -> String {
    let mut out = String::new();
    for (idx, input) in inputs.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(&format_key_input(input));
    }
    out
}

/// Formats a [`KeySeq`] as a space-separated compact keycap sequence.
#[must_use]
pub fn format_key_seq(seq: &KeySeq) -> String {
    format_key_inputs(seq.as_slice())
}

fn format_mods(mods: Mods, out: &mut String) {
    let parts = [
        (Mods::CTRL, "Ctrl"),
        (Mods::CMD, "Cmd"),
        (Mods::ALT, "Alt"),
        (Mods::WIN, "Win"),
        (Mods::SHIFT, "Shift"),
    ];
    for (flag, label) in parts {
        if mods.contains(flag) {
            if !out.is_empty() {
                out.push('+');
            }
            out.push_str(label);
        }
    }
}

fn format_key(key: Key, mods: Mods, out: &mut String) {
    match key {
        Key::Enter => out.push('↵'),
        Key::Up => out.push('↑'),
        Key::Down => out.push('↓'),
        Key::Left => out.push('←'),
        Key::Right => out.push('→'),
        Key::PageUp => out.push_str("PgUp"),
        Key::PageDown => out.push_str("PgDn"),
        Key::Char(' ') => out.push_str("Space"),
        Key::Char('+') => out.push('+'),
        Key::Char(ch) if mods.contains(Mods::CTRL) && ch.is_ascii_lowercase() => {
            out.push(ch.to_ascii_uppercase());
        }
        Key::Char(ch) => out.push(ch),
        other => out.push_str(&other.to_string()),
    }
}
