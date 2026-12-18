//! Compact human-readable keycap formatting for status bars, help modals, pending chords,
//! and canonical parseable TOML key notation for custom keymap scaffolds.

use keybinds::{Key, KeyInput, KeySeq, Mods};

/// Formats a single [`KeyInput`] as a compact terminal keycap label (e.g. `↵`, `Shift+↵`, `Ctrl+K`, `Ctrl+Shift+C`, `↑`).
#[must_use]
pub fn format_key_input(input: &KeyInput) -> String {
    format_input_mode(*input, false)
}

/// Formats a single [`KeyInput`] as canonical parseable TOML key notation
/// (e.g. `Enter`, `Shift+Enter`, `Ctrl+K`, `Ctrl+Shift+C`, `Up`, `PageUp`, `Space`).
#[must_use]
pub fn format_key_input_toml(input: &KeyInput) -> String {
    format_input_mode(*input, true)
}

/// Formats a slice of [`KeyInput`]s as a space-separated key sequence (e.g. `g g`, `Ctrl+X Ctrl+S`).
#[must_use]
pub fn format_key_inputs(inputs: &[KeyInput]) -> String {
    join_inputs(inputs, format_key_input)
}

/// Formats a [`KeySeq`] as a space-separated compact keycap sequence.
#[must_use]
pub fn format_key_seq(seq: &KeySeq) -> String {
    format_key_inputs(seq.as_slice())
}

/// Formats a [`KeySeq`] as a space-separated canonical TOML key sequence (e.g. `"g g"`, `"Ctrl+Shift+C"`).
#[must_use]
pub fn format_key_seq_toml(seq: &KeySeq) -> String {
    join_inputs(seq.as_slice(), format_key_input_toml)
}

fn format_input_mode(input: KeyInput, toml_mode: bool) -> String {
    let mut out = format_mods_prefix(input);
    format_key(input.key(), input.mods(), toml_mode, &mut out);
    out
}

fn join_inputs(inputs: &[KeyInput], format_one: impl Fn(&KeyInput) -> String) -> String {
    let mut out = String::new();
    for (idx, input) in inputs.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(&format_one(input));
    }
    out
}

fn format_mods_prefix(input: KeyInput) -> String {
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
    out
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

fn format_key(key: Key, mods: Mods, toml_mode: bool, out: &mut String) {
    match key {
        Key::Enter => out.push_str(if toml_mode { "Enter" } else { "↵" }),
        Key::Up => out.push_str(if toml_mode { "Up" } else { "↑" }),
        Key::Down => out.push_str(if toml_mode { "Down" } else { "↓" }),
        Key::Left => out.push_str(if toml_mode { "Left" } else { "←" }),
        Key::Right => out.push_str(if toml_mode { "Right" } else { "→" }),
        Key::PageUp => out.push_str(if toml_mode { "PageUp" } else { "PgUp" }),
        Key::PageDown => out.push_str(if toml_mode { "PageDown" } else { "PgDn" }),
        Key::Char(' ') => out.push_str("Space"),
        Key::Char('+') => out.push('+'),
        Key::Char(ch) if mods.contains(Mods::CTRL) && ch.is_ascii_lowercase() => {
            out.push(ch.to_ascii_uppercase());
        }
        Key::Char(ch) => out.push(ch),
        other => out.push_str(&other.to_string()),
    }
}
