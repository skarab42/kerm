//! Native terminal background color synchronization (`OSC 11` / `OSC 111`).
//!
//! Keeps outer window padding and sub-cell margins in supporting terminals (Windows Terminal
//! v1.17+, Kitty, Ghostty, `WezTerm`, Alacritty, iTerm2, VTE) aligned with the active theme's
//! `surface_base`, and restores the user's original terminal background on exit, suspend, or panic.

use std::{
    io::{self, Write, stdout},
    sync::{Mutex, PoisonError},
};

use ratatui::style::Color;
use termina::{
    escape::osc::{DynamicColorNumber, Osc},
    style::RgbColor,
};

static ACTIVE_BACKGROUND_RGB: Mutex<Option<(u8, u8, u8)>> = Mutex::new(None);

/// Encodes an RGB color into an `OSC 11` terminal background color sequence
/// (`\x1b]11;rgb:rrrr/gggg/bbbb\x1b\\`).
#[must_use]
pub fn encode_osc11_background(r: u8, g: u8, b: u8) -> String {
    Osc::ChangeDynamicColors(
        DynamicColorNumber::TextBackgroundColor,
        vec![RgbColor::new(r, g, b).into()],
    )
    .to_string()
}

fn reset_background_seq() -> String {
    Osc::ResetDynamicColor(DynamicColorNumber::TextBackgroundColor).to_string()
}

/// Synchronizes the terminal's native background color with `color` (`theme.surface_base`).
///
/// - When `color` is `Some(Color::Rgb(r, g, b))`, emits `OSC 11` only if the cached RGB differs.
/// - Otherwise (`None` or non-RGB, e.g. transparent theme or `NO_COLOR`), emits `OSC 111` once if
///   a custom background was previously applied.
pub fn sync_terminal_background(color: Option<Color>) {
    sync_terminal_background_with(color, &ACTIVE_BACKGROUND_RGB, write_stdout_background);
}

/// Restores the terminal's original background (`OSC 111`) if a custom `OSC 11` background was
/// previously applied since startup or the last reset.
///
/// Called automatically during terminal teardown (`Drop`, UI-thread panic hook, and `suspend`).
pub fn reset_terminal_background_if_modified() {
    reset_terminal_background_with(&ACTIVE_BACKGROUND_RGB, write_stdout_background);
}

fn sync_terminal_background_with(
    color: Option<Color>,
    cache: &Mutex<Option<(u8, u8, u8)>>,
    emit: impl FnOnce(&str) -> io::Result<()>,
) {
    let Some(Color::Rgb(r, g, b)) = color else {
        reset_terminal_background_with(cache, emit);
        return;
    };
    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if *guard == Some((r, g, b)) {
        return;
    }
    let seq = encode_osc11_background(r, g, b);
    if let Err(err) = emit(&seq) {
        tracing::warn!(error = %err, "failed to write OSC 11 terminal background sequence");
        return;
    }
    *guard = Some((r, g, b));
}

fn reset_terminal_background_with(
    cache: &Mutex<Option<(u8, u8, u8)>>,
    emit: impl FnOnce(&str) -> io::Result<()>,
) {
    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.take().is_none() {
        return;
    }
    drop(guard);
    let seq = reset_background_seq();
    if let Err(err) = emit(&seq) {
        tracing::warn!(error = %err, "failed to reset OSC 111 terminal background");
    }
}

fn write_stdout_background(sequence: &str) -> io::Result<()> {
    let mut out = stdout().lock();
    out.write_all(sequence.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ratatui::style::Color;

    use super::{
        encode_osc11_background, reset_background_seq, reset_terminal_background_with,
        sync_terminal_background_with,
    };

    #[test]
    fn encode_osc11_formats_lowercase_hex_rgb() {
        assert_eq!(
            encode_osc11_background(0x14, 0x13, 0x1d),
            "\x1b]11;rgb:1414/1313/1d1d\x1b\\"
        );
        assert_eq!(
            encode_osc11_background(0x00, 0x0a, 0xff),
            "\x1b]11;rgb:0000/0a0a/ffff\x1b\\"
        );
        assert_eq!(reset_background_seq(), "\x1b]111\x1b\\");
    }

    #[test]
    fn sync_and_reset_deduplicate_and_reemit_after_suspend_reset() {
        let cache = Mutex::new(None);
        let emitted = Mutex::new(Vec::<String>::new());
        let record = |seq: &str| {
            emitted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(seq.to_owned());
            Ok(())
        };
        let snapshot = || {
            emitted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        };

        let dark = "\x1b]11;rgb:1414/1313/1d1d\x1b\\";
        let light = "\x1b]11;rgb:f7f7/f6f6/f2f2\x1b\\";
        let reset = "\x1b]111\x1b\\";

        // First RGB emits OSC 11 once; identical repeated call is a no-op.
        sync_terminal_background_with(Some(Color::Rgb(0x14, 0x13, 0x1d)), &cache, record);
        sync_terminal_background_with(Some(Color::Rgb(0x14, 0x13, 0x1d)), &cache, record);
        assert_eq!(snapshot(), vec![dark]);

        // Switching to a different RGB emits the new OSC 11.
        sync_terminal_background_with(Some(Color::Rgb(0xf7, 0xf6, 0xf2)), &cache, record);
        assert_eq!(snapshot(), vec![dark, light]);

        // Switching to None (transparent / NO_COLOR) emits OSC 111 once; repeated None is a no-op.
        sync_terminal_background_with(None, &cache, record);
        sync_terminal_background_with(None, &cache, record);
        assert_eq!(snapshot().len(), 3);
        assert_eq!(snapshot()[2], reset);

        // Reset when active emits OSC 111 and clears cache so resume re-emits the same RGB.
        sync_terminal_background_with(Some(Color::Rgb(0x14, 0x13, 0x1d)), &cache, record);
        reset_terminal_background_with(&cache, record);
        reset_terminal_background_with(&cache, record);
        sync_terminal_background_with(Some(Color::Rgb(0x14, 0x13, 0x1d)), &cache, record);
        assert_eq!(snapshot(), vec![dark, light, reset, dark, reset, dark]);
    }
}
