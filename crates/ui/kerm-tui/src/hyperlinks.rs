//! Terminal OSC 8 clickable hyperlink capability detection and post-render overlay emission.

use std::io::Write;

use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Attribute, Color as CtColor, SetAttribute, SetBackgroundColor, SetForegroundColor},
};
use kerm_app::is_http_url;
use ratatui::{
    buffer::{Buffer, Cell, CellDiffOption},
    style::{Color, Modifier},
    text::Span,
};

const OSC8_ENV_FLAGS: &[&str] = &[
    "WT_SESSION",
    "KITTY_WINDOW_ID",
    "GHOSTTY_RESOURCES_DIR",
    "WEZTERM_EXECUTABLE",
    "KONSOLE_VERSION",
    "VTE_VERSION",
];

const OSC8_TERM_PROGRAMS: &[&str] = &[
    "ghostty",
    "wezterm",
    "iterm.app",
    "vscode",
    "tabby",
    "hyper",
    "rio",
    "alacritty",
    "warpterminal",
];

const OSC8_TERM_PREFIXES: &[&str] = &[
    "xterm-ghostty",
    "xterm-kitty",
    "wezterm",
    "alacritty",
    "foot",
];

const MODIFIER_ATTRS: &[(Modifier, Attribute)] = &[
    (Modifier::BOLD, Attribute::Bold),
    (Modifier::DIM, Attribute::Dim),
    (Modifier::ITALIC, Attribute::Italic),
    (Modifier::UNDERLINED, Attribute::Underlined),
    (Modifier::SLOW_BLINK, Attribute::SlowBlink),
    (Modifier::RAPID_BLINK, Attribute::RapidBlink),
    (Modifier::REVERSED, Attribute::Reverse),
    (Modifier::HIDDEN, Attribute::Hidden),
    (Modifier::CROSSED_OUT, Attribute::CrossedOut),
];

/// Screen-space cell run belonging to a single OSC 8 clickable hyperlink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperlinkRegion {
    /// Terminal row (0-indexed).
    pub row: u16,
    /// Starting terminal column (0-indexed).
    pub col: u16,
    /// Width of the clickable cell run in terminal columns.
    pub width: u16,
    /// Stable identifier shared across wrapped rows of the same link (`id=kerm-{id}`).
    pub id: u64,
    /// Target HTTP(S) URL.
    pub url: String,
}

/// Detects whether the current process terminal supports OSC 8 clickable hyperlinks.
#[must_use]
pub fn supports_osc8_hyperlinks() -> bool {
    detect_osc8_support(|key| std::env::var(key).ok())
}

/// Pure OSC 8 terminal capability check using an injectable environment lookup.
#[must_use]
pub fn detect_osc8_support(get_env: impl Fn(&str) -> Option<String>) -> bool {
    if is_non_empty(&get_env, "TMUX") {
        return false;
    }
    let term = get_env("TERM").unwrap_or_default().to_ascii_lowercase();
    if term == "dumb" {
        return false;
    }
    let term_program = get_env("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if term_program == "apple_terminal" {
        return false;
    }
    OSC8_ENV_FLAGS.iter().any(|key| is_non_empty(&get_env, key))
        || OSC8_TERM_PROGRAMS.contains(&term_program.as_str())
        || OSC8_TERM_PREFIXES
            .iter()
            .any(|prefix| term.starts_with(prefix))
}

/// Replays each valid [`HyperlinkRegion`] over the rendered [`Buffer`] wrapped in OSC 8
/// hyperlink open/close sequences (`\x1b]8;id=kerm-{id};{url}\x1b\\` ... `\x1b]8;;\x1b\\`).
///
/// # Errors
///
/// Returns any I/O error raised while writing or flushing escape sequences to `out`.
pub fn write_osc8_overlays<W: Write>(
    out: &mut W,
    buf: &Buffer,
    regions: &[HyperlinkRegion],
) -> std::io::Result<()> {
    if regions.is_empty() {
        return Ok(());
    }
    for region in regions {
        write_single_region(out, buf, region)?;
    }
    out.flush()
}

fn write_single_region<W: Write>(
    out: &mut W,
    buf: &Buffer,
    region: &HyperlinkRegion,
) -> std::io::Result<()> {
    if !is_http_url(&region.url) || region.width == 0 {
        return Ok(());
    }
    let area = buf.area;
    if region.row < area.y || region.row >= area.bottom() {
        return Ok(());
    }
    let start_col = region.col.max(area.x);
    let end_col = region.col.saturating_add(region.width).min(area.right());
    if start_col >= end_col {
        return Ok(());
    }

    queue!(out, MoveTo(start_col, region.row))?;
    write!(out, "\x1b]8;id=kerm-{};{}\x1b\\", region.id, region.url)?;
    replay_region_cells(out, buf, region.row, start_col, end_col)?;
    write!(out, "\x1b]8;;\x1b\\")?;
    queue!(out, SetAttribute(Attribute::Reset))
}

fn replay_region_cells<W: Write>(
    out: &mut W,
    buf: &Buffer,
    row: u16,
    start_col: u16,
    end_col: u16,
) -> std::io::Result<()> {
    let mut prev_style: Option<(Color, Color, Modifier)> = None;
    let mut cursor_desynced = false;
    let mut col = start_col;
    while col < end_col {
        let cell = &buf[(col, row)];
        let symbol = cell.symbol();
        let sym_w = u16::try_from(Span::raw(symbol).width()).unwrap_or(1);
        if cell.diff_option == CellDiffOption::Skip || symbol.is_empty() || sym_w == 0 {
            cursor_desynced = true;
            col = col.saturating_add(1);
            continue;
        }
        if col.saturating_add(sym_w) > end_col {
            break;
        }
        if cursor_desynced {
            queue!(out, MoveTo(col, row))?;
            cursor_desynced = false;
        }
        let style_key = (cell.fg, cell.bg, cell.modifier);
        if prev_style != Some(style_key) {
            apply_cell_style(out, cell)?;
            prev_style = Some(style_key);
        }
        out.write_all(symbol.as_bytes())?;
        col = col.saturating_add(sym_w);
    }
    Ok(())
}

fn apply_cell_style<W: Write>(out: &mut W, cell: &Cell) -> std::io::Result<()> {
    queue!(
        out,
        SetAttribute(Attribute::Reset),
        SetForegroundColor(to_crossterm_color(cell.fg)),
        SetBackgroundColor(to_crossterm_color(cell.bg)),
    )?;
    for &(flag, attr) in MODIFIER_ATTRS {
        if cell.modifier.contains(flag) {
            queue!(out, SetAttribute(attr))?;
        }
    }
    Ok(())
}

pub(crate) const fn to_crossterm_color(color: Color) -> CtColor {
    match color {
        Color::Reset => CtColor::Reset,
        Color::Black => CtColor::Black,
        Color::Red => CtColor::DarkRed,
        Color::Green => CtColor::DarkGreen,
        Color::Yellow => CtColor::DarkYellow,
        Color::Blue => CtColor::DarkBlue,
        Color::Magenta => CtColor::DarkMagenta,
        Color::Cyan => CtColor::DarkCyan,
        Color::Gray => CtColor::Grey,
        Color::DarkGray => CtColor::DarkGrey,
        Color::LightRed => CtColor::Red,
        Color::LightGreen => CtColor::Green,
        Color::LightYellow => CtColor::Yellow,
        Color::LightBlue => CtColor::Blue,
        Color::LightMagenta => CtColor::Magenta,
        Color::LightCyan => CtColor::Cyan,
        Color::White => CtColor::White,
        Color::Rgb(r, g, b) => CtColor::Rgb { r, g, b },
        Color::Indexed(i) => CtColor::AnsiValue(i),
    }
}

fn is_non_empty(get_env: &impl Fn(&str) -> Option<String>, key: &str) -> bool {
    get_env(key).is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::{Color, Modifier, Style},
    };

    use super::{HyperlinkRegion, detect_osc8_support, write_osc8_overlays};

    fn env_map<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn detect_osc8_support_recognizes_supported_terminals() {
        assert!(detect_osc8_support(env_map(&[("WT_SESSION", "abc-123")])));
        assert!(detect_osc8_support(env_map(&[("TERM_PROGRAM", "ghostty")])));
        assert!(detect_osc8_support(env_map(&[("KITTY_WINDOW_ID", "1")])));
        assert!(detect_osc8_support(env_map(&[("TERM_PROGRAM", "WezTerm")])));
        assert!(detect_osc8_support(env_map(&[(
            "TERM_PROGRAM",
            "iTerm.app"
        )])));
        assert!(detect_osc8_support(env_map(&[("TERM_PROGRAM", "vscode")])));
        assert!(detect_osc8_support(env_map(&[("TERM", "xterm-ghostty")])));
        assert!(detect_osc8_support(env_map(&[("VTE_VERSION", "7600")])));
        assert!(detect_osc8_support(env_map(&[(
            "GHOSTTY_RESOURCES_DIR",
            "/usr/share/ghostty"
        )])));
        assert!(detect_osc8_support(env_map(&[(
            "TERM_PROGRAM",
            "WarpTerminal"
        )])));
        assert!(detect_osc8_support(env_map(&[("TERM", "foot")])));
        assert!(detect_osc8_support(env_map(&[("TERM", "foot-extra")])));
    }

    #[test]
    fn detect_osc8_support_rejects_unsupported_and_tmux_terminals() {
        assert!(!detect_osc8_support(env_map(&[(
            "TERM_PROGRAM",
            "Apple_Terminal"
        )])));
        assert!(!detect_osc8_support(env_map(&[("TERM", "dumb")])));
        assert!(!detect_osc8_support(env_map(&[
            ("WT_SESSION", "abc-123"),
            ("TMUX", "/tmp/tmux-1000/default,123,0"),
        ])));
        assert!(!detect_osc8_support(env_map(&[])));
    }

    #[test]
    fn write_osc8_overlays_emits_shared_id_across_wrapped_rows() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 3));
        let style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::UNDERLINED);
        buf.set_string(2, 0, "https://exam", style);
        buf.set_string(2, 1, "ple.com/ok", style);

        let regions = vec![
            HyperlinkRegion {
                row: 0,
                col: 2,
                width: 12,
                id: 42,
                url: "https://example.com/ok".to_owned(),
            },
            HyperlinkRegion {
                row: 1,
                col: 2,
                width: 10,
                id: 42,
                url: "https://example.com/ok".to_owned(),
            },
        ];

        let mut out = Vec::new();
        let res = write_osc8_overlays(&mut out, &buf, &regions);
        assert!(res.is_ok());

        let emitted = String::from_utf8_lossy(&out);
        let open_seq = "\x1b]8;id=kerm-42;https://example.com/ok\x1b\\";
        let close_seq = "\x1b]8;;\x1b\\";
        assert_eq!(emitted.matches(open_seq).count(), 2);
        assert_eq!(emitted.matches(close_seq).count(), 2);
        assert!(emitted.contains("https://exam"));
        assert!(emitted.contains("ple.com/ok"));
    }

    #[test]
    fn write_osc8_overlays_clamps_bounds_and_rejects_unsafe_urls() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 2));
        buf.set_string(6, 0, "abcd", Style::default());

        let regions = vec![
            // Out-of-bounds row: skipped
            HyperlinkRegion {
                row: 5,
                col: 0,
                width: 4,
                id: 1,
                url: "https://oob.example".to_owned(),
            },
            // Unsafe URLs: skipped
            HyperlinkRegion {
                row: 0,
                col: 0,
                width: 4,
                id: 2,
                url: "https://bad.example/\x1b[31m".to_owned(),
            },
            HyperlinkRegion {
                row: 0,
                col: 0,
                width: 4,
                id: 3,
                url: "https://bad.example/\x07bell".to_owned(),
            },
            HyperlinkRegion {
                row: 0,
                col: 0,
                width: 4,
                id: 4,
                url: "javascript:alert(1)".to_owned(),
            },
            // Width extending past right edge: clamped to cols 6..10
            HyperlinkRegion {
                row: 0,
                col: 6,
                width: 20,
                id: 7,
                url: "https://clamped.example".to_owned(),
            },
        ];

        let mut out = Vec::new();
        let res = write_osc8_overlays(&mut out, &buf, &regions);
        assert!(res.is_ok());

        let emitted = String::from_utf8_lossy(&out);
        assert!(!emitted.contains("oob.example"));
        assert!(!emitted.contains("bad.example"));
        assert!(!emitted.contains("javascript:"));
        assert!(emitted.contains("\x1b]8;id=kerm-7;https://clamped.example\x1b\\"));
        assert!(emitted.contains("abcd"));
        assert!(emitted.contains("\x1b]8;;\x1b\\"));
    }

    #[test]
    fn write_osc8_overlays_handles_wide_graphemes_and_stops_at_right_edge() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 2));
        buf.set_string(1, 0, "🚀 Docs", Style::default());
        buf.set_string(1, 1, "a🚀", Style::default());

        let regions = vec![
            HyperlinkRegion {
                row: 0,
                col: 1,
                width: 7,
                id: 10,
                url: "https://docs.example".to_owned(),
            },
            // Width 2 covers col 1 ('a') and col 2 (left half of '🚀'), so '🚀' must not overflow.
            HyperlinkRegion {
                row: 1,
                col: 1,
                width: 2,
                id: 11,
                url: "https://edge.example".to_owned(),
            },
        ];

        let mut out = Vec::new();
        let res = write_osc8_overlays(&mut out, &buf, &regions);
        assert!(res.is_ok());

        let emitted = String::from_utf8_lossy(&out);
        assert!(emitted.contains("🚀 Docs"));
        assert!(!emitted.contains("🚀  Docs"));
        let edge_section = emitted
            .split("\x1b]8;id=kerm-11;https://edge.example\x1b\\")
            .nth(1)
            .unwrap_or_default();
        assert!(edge_section.contains('a'));
        assert!(!edge_section.contains('🚀'));
    }

    #[test]
    fn write_osc8_overlays_replays_sgr_styles_across_mid_region_transition() {
        crossterm::style::force_color_output(true);
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        let bold_link = Style::default()
            .fg(Color::Cyan)
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        let plain_link = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::UNDERLINED);
        buf.set_string(0, 0, "Bold", bold_link);
        buf.set_string(4, 0, "Norm", plain_link);

        let regions = vec![HyperlinkRegion {
            row: 0,
            col: 0,
            width: 8,
            id: 20,
            url: "https://styled.example".to_owned(),
        }];

        let mut out = Vec::new();
        let res = write_osc8_overlays(&mut out, &buf, &regions);
        assert!(res.is_ok());

        let emitted = String::from_utf8_lossy(&out);
        let bold_pos = emitted.find("Bold").unwrap_or(usize::MAX);
        let norm_pos = emitted.find("Norm").unwrap_or(0);
        assert!(bold_pos < norm_pos);
        let before_bold = &emitted[..bold_pos];
        let between = &emitted[bold_pos..norm_pos];
        assert!(before_bold.contains("\x1b[1m"), "missing BOLD SGR");
        assert!(before_bold.contains("\x1b[4m"), "missing UNDERLINED SGR");
        assert!(
            before_bold.contains("\x1b[38;5;6m") || before_bold.contains("\x1b[36m"),
            "missing Cyan fg SGR in {before_bold:?}"
        );
        assert!(
            before_bold.contains("\x1b[48;5;8m") || before_bold.contains("\x1b[100m"),
            "missing DarkGray bg SGR in {before_bold:?}"
        );
        assert!(
            between.contains("\x1b[0m"),
            "missing SGR Reset before mid-region style transition"
        );
        assert!(
            !between.contains("\x1b[1m"),
            "BOLD must not be re-enabled for plain_link segment"
        );
        assert!(between.contains("\x1b[4m"), "UNDERLINED must persist");
    }

    #[test]
    fn write_osc8_overlays_reanchors_cursor_after_skipped_and_empty_cells() {
        use ratatui::buffer::CellDiffOption;

        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        buf[(2, 0)].set_symbol("A");
        buf[(3, 0)].set_diff_option(CellDiffOption::Skip);
        buf[(4, 0)].set_symbol("");
        buf[(5, 0)].set_symbol("B");

        let regions = vec![HyperlinkRegion {
            row: 0,
            col: 2,
            width: 4,
            id: 30,
            url: "https://skip.example".to_owned(),
        }];

        let mut out = Vec::new();
        let res = write_osc8_overlays(&mut out, &buf, &regions);
        assert!(res.is_ok());

        let emitted = String::from_utf8_lossy(&out);
        let a_pos = emitted.find('A').unwrap_or(usize::MAX);
        let b_pos = emitted.find('B').unwrap_or(0);
        assert!(a_pos < b_pos);
        // MoveTo(col=5, row=0) is 1-based CSI 1;6H.
        let between = &emitted[a_pos..b_pos];
        assert!(
            between.contains("\x1b[1;6H"),
            "expected MoveTo(5, 0) between A and B, got: {between:?}"
        );
    }
}
