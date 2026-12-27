use ratatui::{
    backend::TestBackend,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

use super::{
    FrameFixes, LineTail, RectRowClear, collect_rect_interior_clears, flush_interior_clears,
    flush_line_tails,
};

#[test]
fn interior_clears_skip_trailing_wide_emoji_and_emit_ech_only() {
    let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
    // Interior is cols 1..10, right border '│' at col 10
    buf.set_string(2, 0, "👍", Style::default());
    buf.set_string(10, 0, "│", Style::default());

    let mut clears = Vec::new();
    collect_rect_interior_clears(&buf, Rect::new(1, 0, 9, 1), &mut clears);
    assert_eq!(
        clears,
        vec![RectRowClear {
            x: 4,
            y: 0,
            count: 6,
            bg: Color::Reset,
        }]
    );

    let mut out = Vec::new();
    flush_interior_clears(&clears, &mut out);
    let emitted = String::from_utf8_lossy(&out);
    assert!(emitted.contains("\x1b[6X"), "expected ECH in {emitted:?}");
    assert!(!emitted.contains("\x1b[K"), "unexpected EL in {emitted:?}");
}

#[test]
fn modal_fixes_emit_bounded_ech_and_reanchor_right_border_on_emoji_rows() {
    let modal = Rect::new(1, 1, 10, 4);
    let mut buf = Buffer::empty(Rect::new(0, 0, 14, 6));
    for y in 2..4 {
        buf.set_string(1, y, "│", Style::default());
        buf.set_string(10, y, "│", Style::default());
    }
    buf.set_string(2, 2, "👍 ok", Style::default());
    buf.set_string(2, 3, "❤️", Style::default());

    let mut fixes = FrameFixes::default();
    fixes.collect_modal_fixes(&buf, modal);

    assert_eq!(
        fixes.interior_clears,
        vec![
            RectRowClear {
                x: 7,
                y: 2,
                count: 3,
                bg: Color::Reset,
            },
            RectRowClear {
                x: 4,
                y: 3,
                count: 6,
                bg: Color::Reset,
            },
        ]
    );
    assert_eq!(fixes.modal_borders.len(), 2);
    assert_eq!(fixes.modal_borders[0].x, 10);
    assert_eq!(fixes.modal_borders[0].y, 2);
    assert_eq!(fixes.modal_borders[0].cell.symbol(), "│");
    assert_eq!(fixes.modal_borders[1].x, 10);
    assert_eq!(fixes.modal_borders[1].y, 3);
    assert_eq!(fixes.modal_borders[1].cell.symbol(), "│");

    let mut backend = TestBackend::new(14, 6);
    let mut out = Vec::new();
    fixes.flush(&mut backend, &mut out);
    let emitted = String::from_utf8_lossy(&out);
    assert!(emitted.contains("\x1b[3X"), "expected ECH in {emitted:?}");
    assert!(emitted.contains("\x1b[6X"), "expected ECH in {emitted:?}");
    assert_eq!(backend.buffer()[(10, 2)].symbol(), "│");
    assert_eq!(backend.buffer()[(10, 3)].symbol(), "│");
}

#[test]
fn frameless_painted_modal_emits_bce_ech_preserving_surface_bg() {
    crossterm::style::force_color_output(true);
    let modal = Rect::new(1, 1, 10, 4);
    let mut buf = Buffer::empty(Rect::new(0, 0, 14, 6));
    let surface_bg = Color::Rgb(35, 38, 52);
    buf.set_style(modal, Style::default().bg(surface_bg));
    for y in modal.y..modal.bottom() {
        buf.set_string(modal.x, y, "┃", Style::default().bg(surface_bg));
    }
    buf.set_string(3, 2, "👍 ok", Style::default().bg(surface_bg));

    let mut fixes = FrameFixes::default();
    fixes.collect_modal_fixes(&buf, modal);
    assert_eq!(
        fixes.interior_clears,
        vec![
            RectRowClear {
                x: 8,
                y: 2,
                count: 2,
                bg: surface_bg,
            },
            RectRowClear {
                x: 2,
                y: 3,
                count: 8,
                bg: surface_bg,
            },
        ]
    );

    let mut out = Vec::new();
    flush_interior_clears(&fixes.interior_clears, &mut out);
    let emitted = String::from_utf8_lossy(&out);
    assert!(
        emitted.contains("\x1b[48;2;35;38;52m") && emitted.contains("\x1b[2X"),
        "expected BCE RGB bg + ECH in {emitted:?}"
    );
}

#[test]
fn strip_tails_and_flush_line_tails_preserve_painted_surface_without_writing_last_col() {
    crossterm::style::force_color_output(true);
    let mut buf = Buffer::empty(Rect::new(0, 0, 12, 2));
    let surface_bg = Color::Rgb(0x18, 0x18, 0x25);
    buf.set_style(buf.area, Style::default().bg(surface_bg));
    buf.set_string(0, 0, "👍 hi", Style::default().bg(surface_bg));

    let mut fixes = FrameFixes::default();
    fixes.collect_line_tails(&buf, buf.area);
    assert_eq!(
        fixes.line_tails,
        vec![
            LineTail {
                x: 5,
                y: 0,
                bg: surface_bg,
            },
            LineTail {
                x: 0,
                y: 1,
                bg: surface_bg,
            },
        ]
    );

    fixes.strip_tails(&mut buf);
    assert_eq!(buf[(4, 0)].bg, surface_bg);
    assert_eq!(buf[(5, 0)].bg, Color::Reset);
    assert_eq!(buf[(11, 0)].bg, Color::Reset);
    assert_eq!(buf[(11, 1)].bg, Color::Reset);

    let mut out = Vec::new();
    flush_line_tails(&fixes.line_tails, &mut out);
    let emitted = String::from_utf8_lossy(&out);
    assert!(
        emitted.contains("\x1b[48;2;24;24;37m") && emitted.contains("\x1b[K"),
        "expected BCE RGB bg + EL in {emitted:?}"
    );
}

#[test]
fn split_reanchors_preserve_distinct_left_and_right_tonal_surfaces() {
    crossterm::style::force_color_output(true);
    let mut buf = Buffer::empty(Rect::new(0, 0, 16, 1));
    let left_bg = Color::Rgb(0x18, 0x18, 0x25);
    let right_bg = Color::Rgb(0x1e, 0x1e, 0x2e);
    let left = Rect::new(0, 0, 8, 1);
    let right = Rect::new(8, 0, 8, 1);
    buf.set_style(left, Style::default().bg(left_bg));
    buf.set_style(right, Style::default().bg(right_bg));
    buf.set_string(0, 0, "👍", Style::default().bg(left_bg));
    buf.set_string(8, 0, "hi", Style::default().bg(right_bg));

    let mut fixes = FrameFixes::default();
    assert!(fixes.collect_split_reanchors(&buf, left, right));
    fixes.strip_tails(&mut buf);
    assert_eq!(buf[(9, 0)].bg, right_bg);
    assert_eq!(buf[(10, 0)].bg, Color::Reset);
    assert_eq!(buf[(15, 0)].bg, Color::Reset);

    let mut backend = TestBackend::new(16, 1);
    let mut out = Vec::new();
    fixes.flush(&mut backend, &mut out);
    let emitted = String::from_utf8_lossy(&out);
    assert!(
        emitted.contains("\x1b[48;2;24;24;37m\x1b[K"),
        "expected left-pane BCE EL in {emitted:?}"
    );
    assert!(
        emitted.contains("\x1b[48;2;30;30;46m\x1b[K"),
        "expected right-pane BCE EL in {emitted:?}"
    );
    assert_eq!(backend.buffer()[(8, 0)].symbol(), "h");
    assert_eq!(backend.buffer()[(9, 0)].symbol(), "i");
}
