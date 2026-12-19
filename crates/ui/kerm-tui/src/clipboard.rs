//! Cross-platform clipboard text copy via OSC 52 (with `tmux` passthrough) and `arboard`.

use std::io::{self, Write, stdout};

use base64::{Engine as _, engine::general_purpose::STANDARD};
pub use kerm_app::clipboard::write_os_clipboard;

use crate::notify::wrap_tmux_passthrough;

/// Encodes `text` as an OSC 52 clipboard escape sequence targeting the system clipboard (`c`).
///
/// When `in_tmux` is `true`, wraps the sequence in a `tmux` DCS passthrough envelope
/// (`\x1bPtmux;...\x1b\\`) with internal `ESC` bytes doubled.
#[must_use]
pub fn encode_osc52_sequence(text: &str, in_tmux: bool) -> String {
    let encoded = STANDARD.encode(text.as_bytes());
    let osc52 = format!("\x1b]52;c;{encoded}\x1b\\");
    wrap_tmux_passthrough(&osc52, in_tmux)
}

/// Writes `text` to the terminal clipboard via OSC 52 on `stdout`, auto-detecting `tmux`.
///
/// # Errors
///
/// Returns any I/O error raised when writing to or flushing `stdout`.
pub fn write_osc52_clipboard(text: &str) -> io::Result<()> {
    let in_tmux = std::env::var_os("TMUX").is_some();
    let seq = encode_osc52_sequence(text, in_tmux);
    let mut out = stdout().lock();
    out.write_all(seq.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::encode_osc52_sequence;

    #[test]
    fn encodes_plain_ascii_osc52() {
        let seq = encode_osc52_sequence("hello world", false);
        assert_eq!(seq, "\x1b]52;c;aGVsbG8gd29ybGQ=\x1b\\");
    }

    #[test]
    fn encodes_utf8_and_emoji_osc52() {
        let seq = encode_osc52_sequence("Café 🚀", false);
        assert_eq!(seq, "\x1b]52;c;Q2Fmw6kg8J+agA==\x1b\\");
    }

    #[test]
    fn wraps_osc52_in_tmux_dcs_passthrough_with_doubled_esc() {
        let seq = encode_osc52_sequence("hello", true);
        assert_eq!(seq, "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x1b\x1b\\\x1b\\");
    }

    #[test]
    fn encodes_empty_text_osc52() {
        assert_eq!(encode_osc52_sequence("", false), "\x1b]52;c;\x1b\\");
        assert_eq!(
            encode_osc52_sequence("", true),
            "\x1bPtmux;\x1b\x1b]52;c;\x1b\x1b\\\x1b\\"
        );
    }
}
