use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use super::{
    EncodedHdImage, GraphicsProtocol, RgbaFrame, clear_hd_graphics, clear_hd_on_deactivate,
    clear_hd_sequence, encode_hd_image, render_frame_halfblocks, render_halfblocks_centered,
    write_hd_image,
};

#[test]
fn encodes_valid_sixel_and_kitty_streams() {
    let frame = RgbaFrame {
        width: 8,
        height: 8,
        rgba: [200, 80, 160, 255].repeat(64),
    };
    let area = Rect::new(4, 2, 20, 10);

    let sixel = encode_hd_image(GraphicsProtocol::Sixel, &frame, area);
    assert!(sixel.is_some());
    if let Some(img) = sixel {
        assert!(img.payload.starts_with("\x1bP0;1;0q"));
        assert!(img.payload.ends_with("\x1b\\"));
    }

    let kitty = encode_hd_image(GraphicsProtocol::Kitty, &frame, area);
    assert!(kitty.is_some());
    if let Some(img) = kitty {
        assert!(img.payload.starts_with("\x1b_Ga=T,f=32,"));
        assert!(img.payload.ends_with("\x1b\\"));
    }

    assert!(encode_hd_image(GraphicsProtocol::Halfblocks, &frame, area).is_none());
    assert_eq!(
        clear_hd_sequence(GraphicsProtocol::Kitty),
        "\x1b_Ga=d,d=A,q=2\x1b\\"
    );
    assert_eq!(clear_hd_sequence(GraphicsProtocol::Sixel), "");
    assert_eq!(clear_hd_sequence(GraphicsProtocol::Halfblocks), "");
}

#[test]
fn renders_halfblocks_preserving_aspect_and_handles_empty() {
    let empty = RgbaFrame {
        width: 0,
        height: 0,
        rgba: Vec::new(),
    };
    assert_eq!(render_frame_halfblocks(&empty, 20, 10).len(), 0);

    let frame = RgbaFrame {
        width: 16,
        height: 8,
        rgba: [120, 200, 80, 255].repeat(16 * 8),
    };
    let lines = render_frame_halfblocks(&frame, 16, 8);
    assert_eq!(lines.len(), 4);
    assert!(lines[0].to_string().contains('▀'));
}

#[test]
fn parses_graphics_protocol_overrides_and_monochrome() {
    assert_eq!(
        GraphicsProtocol::parse_override("kitty"),
        Some(GraphicsProtocol::Kitty)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("SIXEL"),
        Some(GraphicsProtocol::Sixel)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("halfblocks"),
        Some(GraphicsProtocol::Halfblocks)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("off"),
        Some(GraphicsProtocol::Halfblocks)
    );
    assert_eq!(GraphicsProtocol::parse_override("unknown"), None);
    assert!(GraphicsProtocol::Kitty.is_hd());
    assert!(GraphicsProtocol::Sixel.is_hd());
    assert!(!GraphicsProtocol::Halfblocks.is_hd());
    assert_eq!(GraphicsProtocol::Kitty.display_label(), "HD · Kitty");
    assert_eq!(GraphicsProtocol::Sixel.display_label(), "HD · Sixel");
    assert_eq!(GraphicsProtocol::Halfblocks.display_label(), "Halfblocks");
}

#[test]
fn detects_graphics_protocol_from_injected_env() {
    assert_eq!(
        GraphicsProtocol::detect_from_env(true, |_| Some("kitty".to_owned())),
        GraphicsProtocol::Halfblocks
    );
    assert_eq!(
        GraphicsProtocol::detect_from_env(false, |k| {
            (k == "KERM_GRAPHICS").then(|| "sixel".to_owned())
        }),
        GraphicsProtocol::Sixel
    );
    assert_eq!(
        GraphicsProtocol::detect_from_env(false, |k| {
            (k == "TERM_PROGRAM").then(|| "vscode".to_owned())
        }),
        GraphicsProtocol::Halfblocks
    );
    assert_eq!(
        GraphicsProtocol::detect_from_env(false, |k| {
            (k == "KITTY_WINDOW_ID").then(|| "1".to_owned())
        }),
        GraphicsProtocol::Kitty
    );
    assert_eq!(
        GraphicsProtocol::detect_from_env(false, |k| {
            (k == "WT_SESSION").then(|| "guid".to_owned())
        }),
        GraphicsProtocol::Sixel
    );
    assert_eq!(
        GraphicsProtocol::detect_from_env(false, |_| None),
        GraphicsProtocol::Halfblocks
    );
}

#[test]
fn renders_halfblocks_vertically_centered_in_area() {
    let img = RgbaFrame {
        width: 16,
        height: 4,
        rgba: [100, 150, 200, 255].repeat(16 * 4),
    };
    let backend = TestBackend::new(16, 8);
    let Ok(mut terminal) = Terminal::new(backend);
    let Ok(_) = terminal.draw(|f| render_halfblocks_centered(f, Rect::new(0, 0, 16, 8), &img));

    // 16×4 fits into 16×2 halfblock rows; inside an 8-row area pad_top = (8 - 2) / 2 = 3.
    let buf = terminal.backend().buffer();
    for y in 0..8 {
        let row: String = (0..16).map(|x| buf[(x, y)].symbol()).collect();
        if (3..5).contains(&y) {
            assert!(row.contains('▀'), "expected halfblocks on row {y}: {row:?}");
        } else {
            assert!(!row.contains('▀'), "expected padding on row {y}: {row:?}");
        }
    }
}

#[test]
fn encodes_multichunk_kitty_stream_with_continuation_flags() {
    let frame = RgbaFrame {
        width: 120,
        height: 80,
        rgba: [40, 120, 220, 255].repeat(120 * 80),
    };
    let area = Rect::new(0, 0, 40, 20);
    let img = encode_hd_image(GraphicsProtocol::Kitty, &frame, area);
    assert!(img.is_some());
    if let Some(img) = img {
        let chunks: Vec<&str> = img
            .payload
            .split("\x1b\\")
            .filter(|s| !s.is_empty())
            .collect();
        assert!(chunks.len() > 2, "expected >2 Kitty chunks");
        for chunk in &chunks[..chunks.len() - 1] {
            assert!(chunk.contains("m=1;"), "non-final chunk missing m=1");
        }
        assert!(
            chunks[chunks.len() - 1].contains("m=0;"),
            "final chunk missing m=0"
        );
    }
}

#[test]
fn handles_odd_heights_large_bounds_and_malformed_rgba_without_overflow() {
    let odd = RgbaFrame {
        width: 16,
        height: 5,
        rgba: [90, 140, 200, 255].repeat(16 * 5),
    };
    let lines = render_frame_halfblocks(&odd, 16, 40_000);
    assert_eq!(lines.len(), 3);

    let malformed = RgbaFrame {
        width: u32::MAX,
        height: u32::MAX,
        rgba: vec![1, 2, 3, 255],
    };
    assert_eq!(render_frame_halfblocks(&malformed, 8, 4).len(), 4);
    assert!(encode_hd_image(GraphicsProtocol::Kitty, &malformed, Rect::new(0, 0, 8, 4)).is_some());
}

#[test]
fn writes_hd_image_and_clear_sequences_for_kitty_sixel_and_halfblocks() -> std::io::Result<()> {
    let img = EncodedHdImage {
        col: 4,
        row: 2,
        payload: "PAYLOAD".to_owned(),
    };

    // Kitty: clear sequence + MoveTo(col=4, row=2) -> 1-based CSI 3;5H + payload.
    let mut kitty_buf = Vec::new();
    write_hd_image(&mut kitty_buf, GraphicsProtocol::Kitty, &img)?;
    assert_eq!(kitty_buf, b"\x1b_Ga=d,d=A,q=2\x1b\\\x1b[3;5HPAYLOAD");

    let mut kitty_clear = Vec::new();
    clear_hd_graphics(&mut kitty_clear, GraphicsProtocol::Kitty)?;
    assert_eq!(kitty_clear, b"\x1b_Ga=d,d=A,q=2\x1b\\");

    // Sixel: no clear sequence + MoveTo(col=4, row=2) -> 1-based CSI 3;5H + payload.
    let mut sixel_buf = Vec::new();
    write_hd_image(&mut sixel_buf, GraphicsProtocol::Sixel, &img)?;
    assert_eq!(sixel_buf, b"\x1b[3;5HPAYLOAD");

    let mut sixel_clear = Vec::new();
    clear_hd_graphics(&mut sixel_clear, GraphicsProtocol::Sixel)?;
    assert_eq!(sixel_clear, b"");

    // Halfblocks: no-op for both write and clear.
    let mut hb_buf = Vec::new();
    write_hd_image(&mut hb_buf, GraphicsProtocol::Halfblocks, &img)?;
    assert_eq!(hb_buf, b"");

    let mut hb_clear = Vec::new();
    clear_hd_graphics(&mut hb_clear, GraphicsProtocol::Halfblocks)?;
    assert_eq!(hb_clear, b"");

    Ok(())
}

#[test]
fn clears_hd_graphics_only_on_active_to_inactive_transition() {
    let mut buf = Vec::new();
    let mut was_active = false;

    // Inactive -> inactive: no-op.
    assert!(!clear_hd_on_deactivate(
        &mut buf,
        GraphicsProtocol::Kitty,
        &mut was_active,
        false
    ));
    assert!(!was_active);
    assert_eq!(buf, b"");

    // Active -> active: no-op, preserves flag.
    was_active = true;
    assert!(!clear_hd_on_deactivate(
        &mut buf,
        GraphicsProtocol::Kitty,
        &mut was_active,
        true
    ));
    assert!(was_active);
    assert_eq!(buf, b"");

    // Active -> inactive (Kitty): clears flag and emits Kitty delete sequence.
    assert!(clear_hd_on_deactivate(
        &mut buf,
        GraphicsProtocol::Kitty,
        &mut was_active,
        false
    ));
    assert!(!was_active);
    assert_eq!(buf, b"\x1b_Ga=d,d=A,q=2\x1b\\");

    // Active -> inactive (Sixel): clears flag and signals repaint with no escape bytes.
    buf.clear();
    was_active = true;
    assert!(clear_hd_on_deactivate(
        &mut buf,
        GraphicsProtocol::Sixel,
        &mut was_active,
        false
    ));
    assert!(!was_active);
    assert_eq!(buf, b"");
}
