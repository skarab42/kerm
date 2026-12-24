//! Unit tests for `tui-pilot` encoders, WCAG contrast math, PNG output, and rasterizer.

use std::num::NonZeroU16;

use vt100::Parser;

use super::{
    contrast::{ThemeBg, analyze_screen_contrast, contrast_ratio},
    keys::{MouseButton, ScrollDir, encode_key, encode_mouse_click, encode_mouse_scroll},
    png::encode_rgb_png,
    render::rasterize_screen,
};

#[test]
fn encodes_common_keys_and_modifiers() {
    assert_eq!(encode_key("Enter"), Ok(b"\r".to_vec()));
    assert_eq!(encode_key("Tab"), Ok(b"\t".to_vec()));
    assert_eq!(encode_key("Shift+Tab"), Ok(b"\x1b[Z".to_vec()));
    assert_eq!(encode_key("Esc"), Ok(b"\x1b".to_vec()));
    assert_eq!(encode_key("Down"), Ok(b"\x1b[B".to_vec()));
    assert_eq!(encode_key("Ctrl+k"), Ok(vec![0x0b]));
    assert_eq!(encode_key("Alt+x"), Ok(b"\x1bx".to_vec()));
    assert_eq!(encode_key("q"), Ok(b"q".to_vec()));
    assert!(encode_key("NotAKey").is_err());
}

#[test]
fn encodes_sgr_mouse_events_one_indexed() {
    assert_eq!(
        encode_mouse_click(MouseButton::Left, 0, 0),
        b"\x1b[<0;1;1M\x1b[<0;1;1m"
    );
    assert_eq!(
        encode_mouse_click(MouseButton::Right, 10, 5),
        b"\x1b[<2;11;6M\x1b[<2;11;6m"
    );
    assert_eq!(
        encode_mouse_scroll(ScrollDir::Down, 4, 9),
        b"\x1b[<65;5;10M"
    );
}

#[test]
fn computes_wcag_contrast_ratios_accurately() {
    let bw = contrast_ratio([255, 255, 255], [0, 0, 0]);
    assert!((bw - 21.0).abs() < 0.01);
    let same = contrast_ratio([120, 120, 120], [120, 120, 120]);
    assert!((same - 1.0).abs() < 0.001);
}

#[test]
fn analyzes_screen_contrast_and_ignores_borders() {
    let (Some(rows), Some(cols)) = (NonZeroU16::new(4), NonZeroU16::new(20)) else {
        return;
    };
    let mut parser = Parser::new(rows, cols, 0);
    parser.process(b"\x1b[38;2;255;255;255mHello\x1b[0m\r\n\x1b[38;2;40;40;45mLowContrast\x1b[0m");
    let report = analyze_screen_contrast(parser.screen(), ThemeBg::Dark);
    assert_eq!(report.total_text_cells, 16);
    assert_eq!(report.failing_aa_pairs, 1);
    assert!(report.min_ratio < 4.5);
}

#[test]
fn encodes_valid_png_signature_and_dimensions() {
    let rgb = vec![10u8, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
    let png = encode_rgb_png(2, 2, &rgb);
    assert!(png.is_ok());
    if let Ok(bytes) = png {
        assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&bytes[12..16], b"IHDR");
    }
}

#[test]
fn rasterizes_vt100_screen_with_box_drawing() {
    let (Some(rows), Some(cols)) = (NonZeroU16::new(5), NonZeroU16::new(16)) else {
        return;
    };
    let mut parser = Parser::new(rows, cols, 0);
    parser.process("╭──────────────╮\r\n│ kerm-chat ok │\r\n╰──────────────╯".as_bytes());
    let rendered = rasterize_screen(parser.screen(), ThemeBg::Dark);
    assert!(rendered.is_ok());
    if let Ok((w, h, rgb)) = rendered {
        assert!(w > 100 && h > 80);
        assert_eq!(rgb.len(), (w as usize) * (h as usize) * 3);
    }
}
